//! Pure literal systemd command argument formatting; no invocation,
//! filesystem access, authorization or service ownership checks.
//! Product callers must independently admit the intended paths, executable
//! and arguments. This self-contained module is exported as reviewed source.
#![forbid(unsafe_code)]

use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidServiceValue;
impl fmt::Display for InvalidServiceValue {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("invalid literal service value")
    }
}
impl std::error::Error for InvalidServiceValue {}

/// Conservative lexical POSIX path check, independent of the host operating
/// system. It is not proof of existence, canonicality, symlink safety or owner.
pub(crate) fn absolute_posix_path(value: &str) -> bool {
    value.starts_with('/')
        && !value.starts_with("//")
        && !value.chars().any(char::is_control)
        && !value.split('/').any(|part| matches!(part, "." | ".."))
}

/// A single literal systemd command argument, not shell syntax. Reject control
/// characters; prevent systemd specifier and variable interpolation. An empty
/// literal argument is allowed; executable and pathname validation are separate.
pub fn systemd_argument(value: &str) -> Result<String, InvalidServiceValue> {
    // systemd gives a standalone semicolon special command separator
    // semantics. Do not attempt to encode that exceptional argument here.
    if matches!(value, ";" | "\\;") || value.chars().any(char::is_control) {
        return Err(InvalidServiceValue);
    }
    Ok(format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$")
    ))
}

/// Render only literal `ExecStart=` *value*, never an executable action. The
/// caller authorizes the actual executable and each argument. No shell, command
/// prefixes, generated environment expansions or raw unit fragments accepted.
pub fn systemd_exec_start(
    executable: &str,
    arguments: &[&str],
) -> Result<String, InvalidServiceValue> {
    if !absolute_posix_path(executable) || executable == "/" || executable.ends_with('/') {
        return Err(InvalidServiceValue);
    }
    std::iter::once(executable)
        .chain(arguments.iter().copied())
        .map(systemd_argument)
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(" "))
}
