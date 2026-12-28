//! Launch the separately installed Linux desktop app for a fixed product.
//!
//! The product CLI can include this source directly. This does not start a
//! service, use a shell, consult PATH, or transfer an account credential.

use std::{io, path::Path};

const PRODUCTS: &[&str] = &[
    "messaging",
    "workboard",
    "manager",
    "gateway",
    "forge",
    "skillstore",
    "router",
];

/// Replace the product CLI with the separately installed Linux desktop
/// executable and keep the desktop session's existing environment.
pub fn launch(product: &str, port: Option<u16>, open_setup: Option<&Path>) -> io::Result<()> {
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
        env, fs, io,
        os::unix::{fs::MetadataExt, process::CommandExt},
        path::{Path, PathBuf},
        process::Command,
    };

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
                        "Install the Soulsteads {product} desktop app. Expected {name} beside the product executable or in ~/.local/bin."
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
            .filter(|home| home.is_absolute())
            .map(|home| home.join(".local/bin"));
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
                let user = scratch.join(".local/bin");
                private.create(&sibling)?;
                private.recursive(true).create(&user)?;
                let uid = effective_uid()?;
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
