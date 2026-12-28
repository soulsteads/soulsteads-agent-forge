use agent_forge::safety::{private_mkdir, read_private, write_new};
#[test]
fn directory_creation_refuses_link_before_mutating_target() {
    let temp = tempfile::tempdir().unwrap();
    let outside = temp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let alias = temp.path().join("alias");
    std::os::unix::fs::symlink(&outside, &alias).unwrap();
    assert!(private_mkdir(&alias.join("unexpected")).is_err());
    assert!(!outside.join("unexpected").exists());
}
#[test]
fn private_files_refuse_links_and_mutable_aliases() {
    let temp = tempfile::tempdir().unwrap();
    private_mkdir(temp.path()).unwrap();
    let file = temp.path().join("receipt");
    write_new(&file, b"private receipt").unwrap();
    assert_eq!(read_private(&file).unwrap(), b"private receipt");
    let linked = temp.path().join("other");
    std::fs::hard_link(&file, &linked).unwrap();
    assert!(read_private(&file).is_err());
    assert!(write_new(&file, b"replacement").is_err());
}

#[test]
fn occupied_loopback_port_has_an_actionable_diagnostic_without_credentials() {
    use std::{net::TcpListener, process::Command};

    let temp = tempfile::tempdir().unwrap();
    private_mkdir(temp.path()).unwrap();
    let home = temp.path().join("forge");
    let binary = env!("CARGO_BIN_EXE_soulsteads-forge");
    let initialized = Command::new(binary)
        .env_clear()
        .env("HOME", temp.path())
        .arg("--home")
        .arg(&home)
        .arg("init")
        .output()
        .unwrap();
    assert!(initialized.status.success());

    let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = occupied.local_addr().unwrap();
    let credential = "fixture-only-database-password";
    let startup = Command::new(binary)
        .env_clear()
        .env("HOME", temp.path())
        .env(
            "FORGE_DATABASE_URL",
            format!("postgresql://forge:{credential}@{address}/fixture"),
        )
        .arg("--home")
        .arg(&home)
        .args(["serve", "--port", &address.port().to_string()])
        .output()
        .unwrap();
    assert!(!startup.status.success());
    let diagnostic = String::from_utf8(startup.stderr).unwrap();
    assert!(diagnostic.contains(&address.to_string()));
    assert!(diagnostic.contains("already in use") && diagnostic.contains("--port"));
    assert!(!diagnostic.contains(credential));
    drop(occupied);
}

#[cfg(target_os = "linux")]
#[test]
fn service_status_treats_empty_xdg_config_home_as_unset() {
    use std::{ffi::OsStr, process::Command};

    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let status = |xdg: Option<&OsStr>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_soulsteads-forge"));
        command
            .env_clear()
            .env("HOME", &home)
            .current_dir(&home)
            .args(["service", "status", "--json"]);
        if let Some(value) = xdg {
            command.env("XDG_CONFIG_HOME", value);
        }
        command.output().unwrap()
    };
    let unmanaged = serde_json::json!({
        "scope": "user",
        "unit": "agent-forge.service",
        "installed": false,
        "state": "unmanaged",
        "enabled": false,
        "reloadRequired": false
    });
    let explicit = home.join("explicit-config");
    for xdg in [None, Some(OsStr::new("")), Some(explicit.as_os_str())] {
        let result = status(xdg);
        assert!(
            result.status.success(),
            "XDG_CONFIG_HOME={xdg:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap(),
            unmanaged
        );
    }
    let relative = status(Some(OsStr::new("relative-config")));
    assert!(!relative.status.success());
    assert!(relative.stdout.is_empty());
    assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0);
}
