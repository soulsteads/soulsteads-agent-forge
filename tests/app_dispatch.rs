#![cfg(target_os = "linux")]

use std::{
    fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    process::Command,
};

#[test]
fn desktop_dispatch_uses_the_suite_layout_and_explicit_port_first() {
    let home = tempfile::tempdir().unwrap();
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let root = home.path().join(".soulsteads");
    let bin = root.join("bin");
    let forge = root.join("forge");
    let mut private_dir = fs::DirBuilder::new();
    private_dir.mode(0o700);
    private_dir.create(&root).unwrap();
    private_dir.create(&bin).unwrap();
    private_dir.create(&forge).unwrap();
    let desktop = bin.join("soulsteads-forge-desktop");
    fs::write(&desktop, "#!/bin/sh\nexit 93\n").unwrap();
    fs::set_permissions(&desktop, fs::Permissions::from_mode(0o700)).unwrap();

    let xdg = home.path().join("config");
    let legacy = xdg.join("soulsteads/desktop");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("forge.port"), "invalid legacy preference\n").unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_soulsteads-forge"))
            .args(["--url", "http://127.0.0.1:43101", "app"])
            .args(args)
            .env_clear()
            .env("HOME", home.path())
            .env("DISPLAY", ":99")
            .env("XDG_CONFIG_HOME", &xdg)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };

    assert_eq!(
        run(&[]),
        "Native desktop is not included in this headless build.\nBrowser URL when Forge dashboard is running: http://127.0.0.1:43101/\n"
    );
    let preference = forge.join("desktop.port");
    fs::write(&preference, "43102\n").unwrap();
    fs::set_permissions(&preference, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        run(&[]),
        "Native desktop is not included in this headless build.\nBrowser URL when Forge dashboard is running: http://127.0.0.1:43102/\n"
    );
    assert_eq!(
        run(&["--port", "43103"]),
        "Native desktop is not included in this headless build.\nBrowser URL when Forge dashboard is running: http://127.0.0.1:43103/\n"
    );
}
