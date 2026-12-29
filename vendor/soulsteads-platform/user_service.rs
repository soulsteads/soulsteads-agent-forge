//! User-scoped service controls for a product's fixed, locally installed unit.
//!
//! Package with the four adjacent sources and rustix (fs, process) on Unix.
//! Installation, exact product paths, configuration, approval for removal and
//! product readiness remain the caller's responsibility. Never expose this
//! directly to a remote client or derive the unit from a request.
#![forbid(unsafe_code)]

#[path = "control.rs"]
pub mod evidence;
#[path = "systemd_literal.rs"]
pub mod systemd_literal;

use evidence::{ServiceProcessState as State, ServiceScope, ServiceTarget};
use std::{io, path::Path};

const MISSING: &str = "No user service is installed. Run 'service install' first.";
const CONFLICT: &str = "This service does not match the installed user definition. Check its owner, executable, path and any overrides.";
const UNKNOWN: &str =
    "The service change could not be confirmed. Check 'service status' before trying again.";
const DIRECTORY: &str = "Use a user service directory owned by your account without symbolic links or group or other write access. Check the permissions on systemd/user or Library/LaunchAgents before retrying.";

fn error(message: &'static str) -> io::Error {
    io::Error::other(message)
}

/// Prepare the parent of the product's fixed user definition. Newly created
/// directories are private even when the user's umask allows group writes.
/// Never change the mode of a pre-existing directory or follow a symlink.
#[cfg(unix)]
pub fn prepare_directory(path: &Path) -> io::Result<()> {
    use rustix::{
        fs::{mkdirat, open, openat, Mode, OFlags},
        io::Errno,
        process::geteuid,
    };
    use std::{fs::File, os::unix::fs::MetadataExt, path::Component};
    if path.parent().is_none()
        || !path
            .to_str()
            .is_some_and(systemd_literal::absolute_posix_path)
    {
        return Err(error(DIRECTORY));
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut parent = File::from(open("/", flags, Mode::empty())?);
    for component in path.components().skip(1) {
        let Component::Normal(part) = component else {
            return Err(error(DIRECTORY));
        };
        let fd = match openat(&parent, part, flags, Mode::empty()) {
            Ok(fd) => fd,
            Err(Errno::NOENT) => {
                match mkdirat(&parent, part, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(e) => return Err(e.into()),
                }
                openat(&parent, part, flags, Mode::empty()).map_err(|_| error(DIRECTORY))?
            }
            Err(_) => return Err(error(DIRECTORY)),
        };
        parent = File::from(fd);
    }
    let held = parent.metadata()?;
    let current = std::fs::symlink_metadata(path)?;
    if held.uid() != geteuid().as_raw()
        || held.mode() & 0o022 != 0
        || held.dev() != current.dev()
        || held.ino() != current.ino()
    {
        return Err(error(DIRECTORY));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Status,
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
    Uninstall,
}

impl Action {
    fn parse(action: &str) -> io::Result<Self> {
        Ok(match action {
            "status" => Self::Status,
            "start" => Self::Start,
            "stop" => Self::Stop,
            "restart" => Self::Restart,
            "enable" => Self::Enable,
            "disable" => Self::Disable,
            "uninstall" => Self::Uninstall,
            _ => {
                return Err(error(
                    "Choose status, start, stop, restart, enable, disable or uninstall.",
                ))
            }
        })
    }
}

/// Read the arguments after the executable in a literal user unit produced by
/// this product. This does not query or start systemd and is only a hint for
/// local desktop discovery. Validate the exact product argument schema before
/// using a port. Never run these arguments or use them as authorization.
#[cfg(target_os = "linux")]
pub fn installed_arguments(unit: &str, executable: &Path) -> io::Result<Option<Vec<String>>> {
    let target = ServiceTarget::systemd(ServiceScope::User, unit).map_err(|_| error(CONFLICT))?;
    linux::installed_arguments(&target, executable, |_| Ok(executable.to_owned()))
}

/// Manage exactly the calling user's definition. No elevation, package or
/// product data deletion. Require explicit user approval before uninstall.
/// A successful action reports process state, not application readiness.
pub fn control(
    unit: &str,
    launchd_label: Option<&str>,
    path: &Path,
    executable: &Path,
    action: &str,
    json: bool,
) -> io::Result<String> {
    let action = Action::parse(action)?;
    let target = ServiceTarget::systemd(ServiceScope::User, unit).map_err(|_| error(CONFLICT))?;
    let _ = (launchd_label, &target, path, executable, action, json);
    #[cfg(target_os = "linux")]
    return linux::control(target, path, executable, action, json, |_| {
        Ok(executable.to_owned())
    });
    #[cfg(target_os = "macos")]
    return macos::control(
        launchd_label.ok_or_else(|| error("This product has no user LaunchAgent."))?,
        path,
        executable,
        action,
        json,
    );
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "User services require Linux or macOS.",
    ))
}

// Private service copies use the same native definition lock and literal
// checks as a directly installed CLI. Select only from the locked bytes.
#[cfg(target_os = "linux")]
// Only consumers of the optional sixth source file call these hooks.
#[allow(dead_code)]
pub(super) mod selected {
    use super::*;
    use std::path::PathBuf;

    fn target(unit: &str) -> io::Result<ServiceTarget> {
        ServiceTarget::systemd(ServiceScope::User, unit).map_err(|_| error(CONFLICT))
    }

    pub(crate) fn validate(
        unit: &str,
        path: &Path,
        executable: &Path,
        content: &str,
    ) -> io::Result<()> {
        let home = native::home()?;
        if path != linux::user_path(&target(unit)?, &home) {
            return Err(error(CONFLICT));
        }
        linux::validate(content, executable, &home, unit).map(|_| ())
    }

    pub(crate) fn inspect<T>(
        unit: &str,
        path: &Path,
        inspect: impl FnOnce(&str) -> io::Result<T>,
    ) -> io::Result<Option<T>> {
        let expected = linux::user_path(&target(unit)?, &native::home()?);
        let executable = std::env::current_exe()?;
        let Some(file) = native::Definition::open(path, &expected, &executable, Action::Status)?
        else {
            return Ok(None);
        };
        let value = inspect(&file.content)?;
        file.check()?;
        Ok(Some(value))
    }

    pub(crate) fn control(
        unit: &str,
        path: &Path,
        action: &str,
        json: bool,
        select: impl FnOnce(&str) -> io::Result<PathBuf>,
    ) -> io::Result<String> {
        linux::control(
            target(unit)?,
            path,
            &std::env::current_exe()?,
            Action::parse(action)?,
            json,
            select,
        )
    }

    pub(crate) fn arguments(
        unit: &str,
        path: &Path,
        select: impl FnOnce(&str) -> io::Result<PathBuf>,
    ) -> io::Result<Option<Vec<String>>> {
        let target = target(unit)?;
        if path != linux::user_path(&target, &native::home()?) {
            return Err(error(CONFLICT));
        }
        linux::installed_arguments(&target, &std::env::current_exe()?, select)
    }
}

// All interpolated identifiers must already be validated by ServiceTarget.
fn report(target: &ServiceTarget, state: State, enabled: bool, reload: bool, json: bool) -> String {
    let name = target.name();
    let installed = state != State::Unmanaged;
    let state = state.as_str();
    if json {
        return format!(
            r#"{{"scope":"user","unit":"{name}","installed":{installed},"state":"{state}","enabled":{enabled},"reloadRequired":{reload}}}"#
        );
    }
    if !installed {
        return format!("{name} is not installed for this user. Settings and data are unchanged.");
    }
    let at_login = if enabled { "enabled" } else { "disabled" };
    let notice = if reload {
        " The service definition has changed. Restart to apply it."
    } else {
        ""
    };
    format!("{name} is {state}. Start at login is {at_login}.{notice}")
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod native {
    use super::*;
    use rustix::fs::{self as unix, AtFlags, FlockOperation, Mode, OFlags};
    use std::{
        env,
        fs::{self, File},
        io::{ErrorKind, Read},
        os::unix::fs::MetadataExt,
        path::PathBuf,
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    const LIMIT: usize = 64 * 1024;
    const UNAVAILABLE: &str = "Cannot contact the user service manager. Run this command in your own login session without sudo.";
    pub(super) fn home() -> io::Result<PathBuf> {
        env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(|| error("An absolute home directory is required."))
    }

    pub(super) struct Definition<'a> {
        pub(super) path: &'a Path,
        pub(super) content: String,
        file: File,
        directory: File,
    }

    fn contents(file: &File) -> io::Result<String> {
        let mut content = String::new();
        file.take(LIMIT as u64 + 1)
            .read_to_string(&mut content)
            .map_err(|_| error(CONFLICT))?;
        if content.len() > LIMIT || content.is_empty() || content.contains('\0') {
            return Err(error(CONFLICT));
        }
        Ok(content)
    }

    impl<'a> Definition<'a> {
        pub(super) fn open(
            path: &'a Path,
            expected: &Path,
            executable: &Path,
            action: Action,
        ) -> io::Result<Option<Self>> {
            let uid = rustix::process::geteuid().as_raw();
            if uid == 0 || uid != rustix::process::getuid().as_raw() {
                return Err(error(
                    "Use your own login account without sudo to manage a user service.",
                ));
            }
            if path != expected
                || !path.is_absolute()
                || !executable.is_absolute()
                || !path
                    .to_str()
                    .is_some_and(systemd_literal::absolute_posix_path)
                || !executable
                    .to_str()
                    .is_some_and(systemd_literal::absolute_posix_path)
            {
                return Err(error(CONFLICT));
            }
            let metadata = match fs::symlink_metadata(path) {
                Ok(meta) => meta,
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    return match action {
                        Action::Status | Action::Uninstall => Ok(None),
                        _ => Err(error(MISSING)),
                    }
                }
                Err(_) => return Err(error(CONFLICT)),
            };
            let parent = path.parent().ok_or_else(|| error(CONFLICT))?;
            let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            if !metadata.is_file()
                || metadata.uid() != uid
                || metadata.nlink() != 1
                || metadata.mode() & 0o022 != 0
                || metadata.len() > LIMIT as u64
                || fs::canonicalize(path)? != path
            {
                return Err(error(CONFLICT));
            }
            let directory = File::from(unix::open(
                parent,
                flags | OFlags::DIRECTORY,
                Mode::empty(),
            )?);
            let dir_meta = directory.metadata()?;
            if dir_meta.uid() != uid || dir_meta.mode() & 0o022 != 0 {
                return Err(error(DIRECTORY));
            }
            let file = File::from(unix::openat(
                &directory,
                path.file_name().ok_or_else(|| error(CONFLICT))?,
                flags,
                Mode::empty(),
            )?);
            unix::flock(&file, FlockOperation::NonBlockingLockExclusive).map_err(|_| {
                error("Another service change is in progress. Check status in a moment.")
            })?;
            let content = contents(&file)?;
            let result = Self {
                path,
                content,
                file,
                directory,
            };
            result.check()?;
            Ok(Some(result))
        }

        pub(super) fn check(&self) -> io::Result<()> {
            let current = fs::symlink_metadata(self.path)?;
            let held = self.file.metadata()?;
            let reference = self.directory.metadata()?;
            let parent = fs::symlink_metadata(self.path.parent().ok_or_else(|| error(CONFLICT))?)?;
            if current.dev() != held.dev()
                || current.ino() != held.ino()
                || current.nlink() != 1
                || current.uid() != rustix::process::geteuid().as_raw()
                || current.mode() & 0o022 != 0
                || parent.dev() != reference.dev()
                || parent.ino() != reference.ino()
                || parent.mode() & 0o022 != 0
                || parent.uid() != current.uid()
                || fs::canonicalize(self.path)? != self.path
                || contents(&File::open(self.path)?)? != self.content
            {
                return Err(error(CONFLICT));
            }
            Ok(())
        }

        pub(super) fn remove(&self) -> io::Result<()> {
            self.check()?;
            unix::unlinkat(
                &self.directory,
                self.path.file_name().ok_or_else(|| error(CONFLICT))?,
                AtFlags::empty(),
            )?;
            self.directory.sync_all()
        }
    }

    pub(super) struct Output {
        pub(super) code: Option<i32>,
        pub(super) text: String,
    }

    // No manager diagnostics, environment, arguments or raw service data are
    // returned to the caller. Limit the pipe while reading, kill and reap on
    // deadline, and never resubmit an operation that might already have run.
    pub(super) fn run(program: &str, args: &[&str]) -> io::Result<Output> {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C");
        for name in ["HOME", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME"] {
            if let Some(value) = env::var_os(name) {
                command.env(name, value);
            }
        }
        let mut child = command
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| error(UNAVAILABLE))?;
        let result = (|| -> io::Result<Output> {
            let mut pipe = child.stdout.take().ok_or_else(|| error(UNKNOWN))?;
            unix::fcntl_setfl(&pipe, unix::fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
            let deadline = Instant::now() + Duration::from_secs(30);
            let mut data = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                if Instant::now() >= deadline {
                    return Err(error(UNKNOWN));
                }
                match pipe.read(&mut buf) {
                    Ok(0) => {
                        if let Some(exit) = child.try_wait()? {
                            return Ok(Output {
                                code: exit.code(),
                                text: String::from_utf8(data).map_err(|_| error(UNKNOWN))?,
                            });
                        }
                    }
                    Ok(count) => {
                        if data.len() + count > evidence::MAX_PROCESS_OUTPUT_BYTES {
                            return Err(error(UNKNOWN));
                        }
                        data.extend_from_slice(&buf[..count]);
                        continue;
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => return Err(error(UNKNOWN)),
                }
                thread::sleep(Duration::from_millis(10));
            }
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
}

#[cfg(target_os = "linux")]
#[path = "service_systemd.rs"]
mod linux;
#[cfg(any(target_os = "macos", all(target_os = "linux", test)))]
#[cfg_attr(target_os = "linux", allow(dead_code))]
#[path = "service_launchd.rs"]
mod macos;
