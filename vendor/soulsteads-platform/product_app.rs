//! Launch the separately installed Linux desktop app for a fixed product.
//!
//! The product CLI can include this source directly. This does not start a
//! service, use a shell, consult PATH, or transfer an account credential.

use std::{io, path::Path};

#[cfg(target_os = "linux")]
#[path = "user_layout.rs"]
pub(crate) mod user_layout;

const PRODUCTS: &[&str] = &[
    "messaging",
    "workboard",
    "manager",
    "gateway",
    "forge",
    "skillstore",
    "router",
];

fn validate(product: &str, port: Option<u16>) -> io::Result<()> {
    if !PRODUCTS.contains(&product) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "This product has no native desktop app.",
        ));
    }
    if port == Some(0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose a nonzero local port.",
        ));
    }
    Ok(())
}

/// Resolve an explicit port, then the user's per-product desktop preference.
/// Only discover a saved listener or use the product default on `None`.
/// A setup launcher still needs independent product and port verification.
pub fn preferred_port(product: &str, explicit: Option<u16>) -> io::Result<Option<u16>> {
    validate(product, explicit)?;
    #[cfg(target_os = "linux")]
    if explicit.is_none() {
        return linux::preference(product);
    }
    Ok(explicit)
}

/// Replace the product CLI with the separately installed Linux desktop
/// executable and keep the desktop session's existing environment.
pub fn launch(product: &str, port: Option<u16>, open_setup: Option<&Path>) -> io::Result<()> {
    let port = preferred_port(product, port)?;
    if open_setup.is_some_and(|path| {
        !path.is_absolute()
            || path
                .file_name()
                .is_none_or(|name| name != "open-setup.html")
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose the absolute path to the private open-setup.html file.",
        ));
    }

    #[cfg(target_os = "linux")]
    return linux::launch(product, port, open_setup);

    #[cfg(not(target_os = "linux"))]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Soulsteads product desktop apps are currently available on Linux.",
    ))
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        env, fs,
        io::{self, Read},
        os::unix::{fs::MetadataExt, process::CommandExt},
        path::{Path, PathBuf},
        process::Command,
    };

    pub(super) fn preference(product: &str) -> io::Result<Option<u16>> {
        let home = env::var_os("HOME").map(PathBuf::from);
        match home {
            Some(home) => read_preference(&home, product),
            None => Ok(None),
        }
    }

    fn read_preference(home: &Path, product: &str) -> io::Result<Option<u16>> {
        let root = super::user_layout::config_root(home).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Choose an absolute user home.")
        })?;
        let path = super::user_layout::product_dir(&root, product).join("desktop.port");
        let invalid = || {
            io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Use a regular file containing one TCP port from 1 to 65535 at {}, or pass --port PORT.", path.display()),
        )
        };
        let before = match fs::symlink_metadata(&path) {
            Ok(value) => value,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        // Do not block on a pipe, follow a file link or read an arbitrary data file.
        if !before.is_file() || before.len() > 64 || !trusted_owner(&before, effective_uid()?) {
            return Err(invalid());
        }
        let file = fs::File::open(&path)?;
        let info = file.metadata()?;
        if info.dev() != before.dev() || info.ino() != before.ino() {
            return Err(invalid());
        }
        let mut contents = String::new();
        file.take(65)
            .read_to_string(&mut contents)
            .map_err(|_| invalid())?;
        let value = contents.trim();
        if contents.len() > 64 || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        value
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .map(Some)
            .ok_or_else(invalid)
    }

    pub(super) fn launch(
        product: &str,
        port: Option<u16>,
        open_setup: Option<&Path>,
    ) -> io::Result<()> {
        let name = format!("soulsteads-{product}-desktop");
        let uid = effective_uid()?;
        let executable = env::current_exe()?;
        let home = env::var_os("HOME").map(PathBuf::from);
        let target = find_executable(executable.parent(), home.as_deref(), &name, uid)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!(
                        "Install the Soulsteads {product} desktop app. Expected {name} beside the product executable or in ~/.soulsteads/bin."
                    ),
                )
            })?;

        if ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .all(|variable| env::var_os(variable).is_none_or(|value| value.is_empty()))
        {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Run the app command in your Linux graphical session.",
            ));
        }

        let mut command = Command::new(&target);
        if let Some(port) = port {
            command.arg("--port").arg(port.to_string());
        }
        if let Some(path) = open_setup {
            command.arg("--open-setup").arg(path);
        }
        let error = command.exec();
        Err(io::Error::new(
            error.kind(),
            format!(
                "Could not start {name}. Check the Linux desktop app and its WebKitGTK installation. {error}"
            ),
        ))
    }

    fn effective_uid() -> io::Result<u32> {
        // Linux already needs procfs to resolve current_exe. The second Uid
        // field here is the effective UID, independent of the process environment.
        fs::read_to_string("/proc/self/status")?
            .lines()
            .find_map(|line| line.strip_prefix("Uid:"))
            .and_then(|ids| ids.split_ascii_whitespace().nth(1))
            .and_then(|id| id.parse().ok())
            .ok_or_else(|| io::Error::other("Could not identify the current Linux account."))
    }

    fn find_executable(
        sibling: Option<&Path>,
        home: Option<&Path>,
        name: &str,
        uid: u32,
    ) -> Option<PathBuf> {
        let user_bin = home
            .and_then(super::user_layout::config_root)
            .map(|root| super::user_layout::bin_dir(&root));
        let find = |directory: &Path| trusted_executable(&directory.join(name), name, uid);
        sibling
            .and_then(find)
            .or_else(|| user_bin.as_deref().and_then(find))
    }

    fn trusted_executable(path: &Path, name: &str, uid: u32) -> Option<PathBuf> {
        let path = fs::canonicalize(path).ok()?;
        // The desktop executable identifies its product from its on-disk basename.
        if path.file_name().is_none_or(|basename| basename != name) {
            return None;
        }
        let binary = fs::metadata(&path).ok()?;
        if !binary.is_file()
            || binary.mode() & 0o111 == 0
            || !trusted_owner(&binary, uid)
            || binary.mode() & 0o022 != 0
        {
            return None;
        }
        for parent in path.ancestors().skip(1) {
            let info = fs::metadata(parent).ok()?;
            // Root-owned sticky directories such as /tmp allow private
            // descendants while protecting names owned by another account.
            if !info.is_dir()
                || !trusted_owner(&info, uid)
                || (info.mode() & 0o022 != 0 && !(info.uid() == 0 && info.mode() & 0o1000 != 0))
            {
                return None;
            }
        }
        Some(path)
    }

    fn trusted_owner(info: &fs::Metadata, uid: u32) -> bool {
        info.uid() == 0 || info.uid() == uid
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{
            os::unix::fs::{symlink, DirBuilderExt, PermissionsExt},
            time::{SystemTime, UNIX_EPOCH},
        };

        #[test]
        fn explicit_ports_win_and_preferences_are_local_to_one_product() -> io::Result<()> {
            assert_eq!(
                super::super::preferred_port("router", Some(4014))?,
                Some(4014)
            );
            assert!(super::super::preferred_port("router", Some(0)).is_err());
            assert!(super::super::preferred_port("../elsewhere", None).is_err());
            let scratch = env::temp_dir().join(format!(
                "soulsteads-port-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let dir = scratch.join(".soulsteads/router");
            fs::DirBuilder::new()
                .mode(0o700)
                .recursive(true)
                .create(&dir)?;
            let result = (|| -> io::Result<()> {
                let path = dir.join("desktop.port");
                let legacy = scratch.join(".config/soulsteads/desktop");
                fs::create_dir_all(&legacy)?;
                fs::write(legacy.join("router.port"), "4001")?;
                assert_eq!(read_preference(&scratch, "router")?, None);
                fs::write(&path, " 4199\n")?;
                assert_eq!(read_preference(&scratch, "router")?, Some(4199));
                assert_eq!(read_preference(&scratch, "messaging")?, None);
                for input in [
                    "",
                    "0",
                    "65536",
                    "4\n5",
                    "+80",
                    "http://localhost:4100",
                    &"1".repeat(65),
                ] {
                    fs::write(&path, input)?;
                    assert!(read_preference(&scratch, "router").is_err());
                }
                fs::remove_file(&path)?;
                fs::write(dir.join("other.port"), "7878")?;
                symlink("other.port", &path)?;
                assert!(read_preference(&scratch, "router").is_err());
                Ok(())
            })();
            fs::remove_dir_all(scratch)?;
            result
        }

        #[test]
        fn finds_only_the_fixed_executable_in_a_trusted_installation() -> io::Result<()> {
            let name = "soulsteads-messaging-desktop";
            let scratch = env::temp_dir().join(format!(
                "soulsteads-desktop-app-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let mut private = fs::DirBuilder::new();
            private.mode(0o700).create(&scratch)?;
            let result = (|| -> io::Result<()> {
                let sibling = scratch.join("sibling");
                let user = scratch.join(".soulsteads/bin");
                private.create(&sibling)?;
                private.recursive(true).create(&user)?;
                let uid = effective_uid()?;
                let legacy = scratch.join(".local/bin");
                private.create(&legacy)?;
                let old = legacy.join(name);
                fs::write(&old, b"legacy placeholder")?;
                fs::set_permissions(&old, fs::Permissions::from_mode(0o755))?;
                assert_eq!(
                    find_executable(Some(&sibling), Some(&scratch), name, uid),
                    None
                );
                let local = user.join(name);
                fs::write(&local, b"local placeholder")?;
                fs::set_permissions(&local, fs::Permissions::from_mode(0o755))?;
                assert_eq!(
                    find_executable(Some(&sibling), Some(&scratch), name, uid),
                    Some(local.clone())
                );

                let beside_cli = sibling.join(name);
                fs::write(&beside_cli, b"sibling placeholder")?;
                fs::set_permissions(&beside_cli, fs::Permissions::from_mode(0o755))?;
                assert_eq!(
                    find_executable(Some(&sibling), Some(&scratch), name, uid),
                    Some(beside_cli.clone())
                );

                fs::set_permissions(&beside_cli, fs::Permissions::from_mode(0o777))?;
                assert_eq!(
                    find_executable(Some(&sibling), Some(&scratch), name, uid),
                    Some(local.clone())
                );

                fs::remove_file(beside_cli)?;
                symlink(&local, sibling.join("soulsteads-router-desktop"))?;
                assert_ne!(
                    find_executable(
                        Some(&sibling),
                        Some(&scratch),
                        "soulsteads-router-desktop",
                        uid
                    ),
                    Some(local)
                );
                Ok(())
            })();
            fs::remove_dir_all(scratch)?;
            result
        }
    }
}
