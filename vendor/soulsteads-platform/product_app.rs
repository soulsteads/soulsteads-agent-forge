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
    let resolved_port = preferred_port(product, port)?;
    #[cfg(not(target_os = "linux"))]
    let _ = resolved_port;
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
    return linux::launch(product, resolved_port, open_setup);

    #[cfg(not(target_os = "linux"))]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Soulsteads product desktop apps are currently available on Linux.",
    ))
}

#[cfg(all(test, not(target_os = "linux")))]
mod non_linux_tests {
    use super::*;

    #[test]
    fn launch_validates_inputs_before_reporting_unsupported() {
        let invalid_setup = Some(Path::new("relative.html"));
        let error = launch("../elsewhere", Some(0), invalid_setup).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(error.to_string(), "This product has no native desktop app.");

        let error = launch("manager", Some(0), invalid_setup).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(error.to_string(), "Choose a nonzero local port.");

        let error = launch("manager", Some(4020), invalid_setup).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("open-setup.html"));

        assert_eq!(
            launch("manager", Some(4020), None).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(
            launch("manager", None, None).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        env, fs,
        io::{self, Read, Write},
        net::{SocketAddr, TcpStream},
        os::unix::fs::MetadataExt,
        path::{Path, PathBuf},
        process::Command,
        time::{Duration, Instant},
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
        let target = find_executable(executable.parent(), home.as_deref(), &name, uid);
        let graphical = ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|variable| env::var_os(variable).is_some_and(|value| !value.is_empty()));

        if let Some(target) = target.filter(|_| graphical) {
            if run_desktop(&target, port, open_setup) {
                return Ok(());
            }
            eprintln!("The desktop app could not start. Trying the local web console.");
        }
        fallback(product, port, open_setup.is_some())
    }

    fn run_desktop(target: &Path, port: Option<u16>, open_setup: Option<&Path>) -> bool {
        let mut command = Command::new(target);
        if let Some(port) = port {
            command.arg("--port").arg(port.to_string());
        }
        if let Some(path) = open_setup {
            command.arg("--open-setup").arg(path);
        }
        command.status().is_ok_and(|status| status.success())
    }

    // Probe the fixed loopback origin without a proxy, redirects, or credentials.
    // Only report a URL when the listener identifies itself as the chosen product.
    fn fallback(product: &str, port: Option<u16>, setup: bool) -> io::Result<()> {
        let (default_port, entry) = match product {
            "messaging" => (8787, "/"),
            "workboard" => (7878, "/"),
            "manager" => (7810, "/"),
            "gateway" => (8081, "/console"),
            "forge" => (8110, "/"),
            "skillstore" => (8765, "/"),
            "router" => (4012, "/dashboard"),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Unknown product.",
                ))
            }
        };
        let port = port.unwrap_or(default_port);
        probe(product, port, entry)?;
        let url = format!("http://127.0.0.1:{port}{entry}");
        println!("Open the local console: {url}");
        if setup {
            return Err(io::Error::new(io::ErrorKind::InvalidInput,
                "The private setup launcher still needs validation. Follow the product's private setup instructions."));
        }
        Ok(())
    }

    fn probe(product: &str, port: u16, entry: &str) -> io::Result<()> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "The local listener did not identify itself as the expected product.",
            )
        };
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        let deadline = Instant::now() + Duration::from_secs(3);
        let remaining = || {
            deadline
                .checked_duration_since(Instant::now())
                .filter(|time| !time.is_zero())
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        "The local service did not respond in time.",
                    )
                })
        };
        let mut path = entry.to_owned();
        for _ in 0..5 {
            let mut stream = TcpStream::connect_timeout(&address, remaining()?).map_err(|_| {
                io::Error::new(io::ErrorKind::NotConnected,
                    "The local service is not running or is not reachable. Start it before opening the app.")
            })?;
            stream.set_write_timeout(Some(remaining()?))?;
            write!(
                stream,
                "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
            )?;
            let mut response = Vec::new();
            let mut chunk = [0u8; 1024];
            let end = loop {
                stream.set_read_timeout(Some(remaining()?))?;
                let count = stream.read(&mut chunk)?;
                if count == 0 || response.len() + count > 16384 {
                    return Err(invalid());
                }
                response.extend_from_slice(&chunk[..count]);
                if let Some(offset) = response.windows(4).position(|window| window == b"\r\n\r\n") {
                    break offset + 4;
                }
            };
            let headers = std::str::from_utf8(&response[..end]).map_err(|_| invalid())?;
            let mut lines = headers.lines();
            let status = lines
                .next()
                .and_then(|line| {
                    let mut parts = line.split_whitespace();
                    let version = parts.next()?;
                    let code = parts.next()?.parse::<u16>().ok()?;
                    matches!(version, "HTTP/1.0" | "HTTP/1.1").then_some(code)
                })
                .ok_or_else(invalid)?;
            let fields: Vec<_> = lines.filter_map(|line| line.split_once(':')).collect();
            if (200..300).contains(&status) {
                let identities: Vec<_> = fields
                    .iter()
                    .filter_map(|(name, value)| {
                        name.eq_ignore_ascii_case("x-soulsteads-product")
                            .then_some(value.trim())
                    })
                    .collect();
                return if identities == [product] {
                    Ok(())
                } else {
                    Err(invalid())
                };
            }
            if !(300..400).contains(&status) {
                return Err(invalid());
            }
            let locations: Vec<_> = fields
                .iter()
                .filter_map(|(name, value)| {
                    name.eq_ignore_ascii_case("location")
                        .then_some(value.trim())
                })
                .collect();
            let [location] = locations.as_slice() else {
                return Err(invalid());
            };
            // Only absolute paths on the same numerical loopback origin. Never
            // send credentials or follow an authority, backslash, or controls.
            if !location.starts_with('/')
                || location.starts_with("//")
                || location
                    .bytes()
                    .any(|b| b <= b' ' || b == b'\\' || b == 0x7f)
            {
                return Err(invalid());
            }
            path = (*location).to_owned();
        }
        Err(invalid())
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

        fn consume_request(stream: &mut TcpStream) {
            let mut request = Vec::new();
            let mut byte = [0; 1];
            while !request.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
        }

        #[test]
        fn browser_fallback_requires_the_expected_running_product() -> io::Result<()> {
            use std::net::TcpListener;
            use std::thread;

            for (identity, expected) in [("router", true), ("gateway", false)] {
                let listener = TcpListener::bind("127.0.0.1:0")?;
                let port = listener.local_addr()?.port();
                let server = thread::spawn(move || {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut request = Vec::new();
                    let mut byte = [0; 1];
                    while !request.ends_with(b"\r\n\r\n") {
                        stream.read_exact(&mut byte).unwrap();
                        request.push(byte[0]);
                    }
                    assert!(request.starts_with(b"GET /dashboard HTTP/1.1\r\n"));
                    write!(stream, "HTTP/1.1 200 OK\r\nX-Soulsteads-Product: {identity}\r\nContent-Length: 0\r\n\r\n").unwrap();
                });
                assert_eq!(fallback("router", Some(port), false).is_ok(), expected);
                server.join().unwrap();
            }
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let port = listener.local_addr()?.port();
            drop(listener);
            assert_eq!(
                fallback("router", Some(port), false).unwrap_err().kind(),
                io::ErrorKind::NotConnected
            );
            Ok(())
        }

        #[test]
        fn failed_companion_and_private_setup_do_not_bypass_validation() -> io::Result<()> {
            use std::net::TcpListener;
            use std::thread;
            assert!(!run_desktop(Path::new("/bin/false"), None, None));
            assert!(!run_desktop(Path::new("/no/such/desktop"), None, None));
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let port = listener.local_addr()?.port();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                consume_request(&mut stream);
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nX-Soulsteads-Product: router\r\n\r\n")
                    .unwrap();
            });
            let error = fallback("router", Some(port), true).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            server.join().unwrap();
            Ok(())
        }

        #[test]
        fn redirects_stay_on_loopback_and_require_successful_identity() -> io::Result<()> {
            use std::net::TcpListener;
            use std::thread;
            for (location, expected) in [("/login", true), ("//evil.invalid/", false)] {
                let listener = TcpListener::bind("127.0.0.1:0")?;
                let port = listener.local_addr()?.port();
                let server = thread::spawn(move || {
                    let (mut stream, _) = listener.accept().unwrap();
                    consume_request(&mut stream);
                    write!(stream, "HTTP/1.1 302 Found\r\nLocation: {location}\r\n\r\n").unwrap();
                    if expected {
                        let (mut stream, _) = listener.accept().unwrap();
                        consume_request(&mut stream);
                        stream
                            .write_all(b"HTTP/1.1 200 OK\r\nX-Soulsteads-Product: router\r\n\r\n")
                            .unwrap();
                    }
                });
                assert_eq!(probe("router", port, "/dashboard").is_ok(), expected);
                server.join().unwrap();
            }
            Ok(())
        }

        #[test]
        fn slow_listener_cannot_extend_the_deadline() -> io::Result<()> {
            use std::net::TcpListener;
            use std::thread;
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let port = listener.local_addr()?.port();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                consume_request(&mut stream);
                for _ in 0..8 {
                    if stream.write_all(b"x").is_err() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(500));
                }
            });
            let started = Instant::now();
            assert!(probe("router", port, "/dashboard").is_err());
            assert!(started.elapsed() < Duration::from_millis(3800));
            server.join().unwrap();
            Ok(())
        }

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
