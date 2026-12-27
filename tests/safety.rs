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
