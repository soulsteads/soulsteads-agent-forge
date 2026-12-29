//! Manage a validated user unit through systemd.
use super::*;
use evidence::{
    parse_systemd_observation, ActionOutcome, ProcessResult, ServiceAction, ServiceActionPlan,
    ServiceActionReceipt, ServiceObservation,
};
use native::{home, Definition};
use std::{env, path::PathBuf};

const FIELDS: &str = "--property=Id,LoadState,ActiveState,SubState,MainPID,InvocationID,UnitFileState,FragmentPath,DropInPaths,NeedDaemonReload";
const UNAVAILABLE: &str =
    "Could not inspect the user service. Check 'systemctl --user status' in your login session.";
const UNLOADED: &str = "The user manager has not loaded this definition. Check XDG_CONFIG_HOME and run 'systemctl --user daemon-reload'.";
const TRANSIENT: &str =
    "The service is changing or its state is unknown. Check 'service status' in a moment.";

fn systemctl(args: &[&str]) -> io::Result<String> {
    let mut options = vec!["--user", "--no-pager", "--no-ask-password"];
    options.extend_from_slice(args);
    let output = native::run("/usr/bin/systemctl", &options)?;
    if output.code != Some(0) {
        return Err(error(if args.first() == Some(&"show") {
            UNAVAILABLE
        } else {
            UNKNOWN
        }));
    }
    Ok(output.text)
}

fn matches_executable(command: &str, executable: &Path, home: &Path) -> bool {
    if command.split_ascii_whitespace().any(|word| word == ";") {
        return false;
    }
    let Some(path) = executable.to_str() else {
        return false;
    };
    let matches = |token: &str| {
        command
            .strip_prefix(token)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
    };
    if systemd_literal::systemd_argument(path).is_ok_and(|quoted| matches(&quoted))
        || (!path.contains(['\\', '"', '\'', ' ', '%', '$', ';']) && matches(path))
    {
        return true;
    }
    // Gateway intentionally uses this one reviewed user-home specifier.
    executable == home.join(".soulsteads/bin/soulsteads-agent-gateway")
        && matches("\"%h/.soulsteads/bin/soulsteads-agent-gateway\"")
}

// Router checks the exact same absolute configuration before starting.
// Admit only its own literal renderer, never a second arbitrary command.
fn router_preflight(executable: &Path, check: &str, start: &str) -> bool {
    let Some(quoted) = executable
        .to_str()
        .and_then(|p| systemd_literal::systemd_argument(p).ok())
    else {
        return false;
    };
    let Some(config) = check.strip_prefix(&format!("{quoted} --check-config ")) else {
        return false;
    };
    if start != format!("{quoted} {config}") {
        return false;
    }
    let Ok(arguments) = literal_arguments(start, executable) else {
        return false;
    };
    matches!(arguments.as_slice(), [path] if systemd_literal::absolute_posix_path(path)
        && path.len() > 1 && !path.ends_with('/'))
}

// Accept the product renderers' literal user definitions. Avoid aliases,
// additional units, command hooks, continuations and alternate executables.
pub(super) fn validate<'a>(
    content: &'a str,
    executable: &Path,
    home: &Path,
    unit: &str,
) -> io::Result<&'a str> {
    let mut section = "";
    let mut start = None;
    let mut preflight = None;
    let mut wanted = false;
    for line in content.lines().map(str::trim) {
        if line.ends_with('\\') {
            return Err(error(CONFLICT));
        }
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if matches!(line, "[Unit]" | "[Service]" | "[Install]") {
            section = line;
            continue;
        }
        let (key, value) = line.split_once('=').ok_or_else(|| error(CONFLICT))?;
        let (key, value) = (key.trim(), value.trim());
        match (section, key) {
            ("[Service]", "ExecStart")
                if start.is_none() && matches_executable(value, executable, home) =>
            {
                start = Some(value)
            }
            ("[Service]", "ExecStartPre")
                if preflight.is_none() && unit == "soulsteads-router.service" =>
            {
                preflight = Some(value)
            }
            ("[Install]", "WantedBy") if !wanted && value == "default.target" => wanted = true,
            ("[Service]", field)
                if !field.starts_with("Exec")
                    && !matches!(
                        field,
                        "User" | "Group" | "DynamicUser" | "RootDirectory" | "RootImage"
                    ) => {}
            ("[Unit]", "Description" | "After" | "Wants" | "Documentation") => {}
            _ => return Err(error(CONFLICT)),
        }
    }
    let start = start.ok_or_else(|| error(CONFLICT))?;
    if !wanted || preflight.is_some_and(|check| !router_preflight(executable, check, start)) {
        return Err(error(CONFLICT));
    }
    Ok(start)
}

// Decode exactly the format emitted by systemd_exec_start. This is deliberately
// narrower than systemd syntax and accepts no variable or specifier expansion.
fn literal_arguments(command: &str, executable: &Path) -> io::Result<Vec<String>> {
    let prefix = executable
        .to_str()
        .and_then(|path| systemd_literal::systemd_argument(path).ok())
        .ok_or_else(|| error(CONFLICT))?;
    let mut rest = command
        .strip_prefix(&prefix)
        .ok_or_else(|| error(CONFLICT))?;
    let mut arguments = Vec::new();
    while !rest.is_empty() {
        let word = rest.strip_prefix(" \"").ok_or_else(|| error(CONFLICT))?;
        let mut chars = word.chars();
        let mut value = String::new();
        loop {
            match chars.next().ok_or_else(|| error(CONFLICT))? {
                '"' => break,
                '\\' => match chars.next() {
                    Some(ch @ ('\\' | '"')) => value.push(ch),
                    _ => return Err(error(CONFLICT)),
                },
                ch @ ('$' | '%') if chars.next() != Some(ch) => return Err(error(CONFLICT)),
                ch => value.push(ch),
            }
        }
        let literal = systemd_literal::systemd_argument(&value).map_err(|_| error(CONFLICT))?;
        rest = rest[1..]
            .strip_prefix(&literal)
            .ok_or_else(|| error(CONFLICT))?;
        arguments.push(value);
    }
    Ok(arguments)
}

pub(super) fn user_path(target: &ServiceTarget, home: &Path) -> PathBuf {
    let config = config_home(home, env::var_os("XDG_CONFIG_HOME"));
    config.join("systemd/user").join(target.name())
}

fn config_home(home: &Path, directory: Option<std::ffi::OsString>) -> PathBuf {
    directory
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
}

pub(super) fn installed_arguments(
    target: &ServiceTarget,
    executable: &Path,
    select: impl FnOnce(&str) -> io::Result<PathBuf>,
) -> io::Result<Option<Vec<String>>> {
    let home = home()?;
    let path = user_path(target, &home);
    let Some(file) = Definition::open(&path, &path, executable, Action::Status)? else {
        return Ok(None);
    };
    let selected = select(&file.content)?;
    let command = validate(&file.content, &selected, &home, target.name())?;
    let arguments = literal_arguments(command, &selected)?;
    file.check()?;
    Ok(Some(arguments))
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    process: ServiceObservation,
    enabled: bool,
    reload: bool,
    waiting_to_restart: bool,
}
impl Snapshot {
    fn report(&self, json: bool) -> String {
        report(
            self.process.target(),
            self.process.state(),
            self.enabled,
            self.reload,
            json,
        )
    }
}

// Project only the approved process fields into the shared typed parser.
// Fragment path and overrides must independently match before any effect.
fn parse(text: &str, target: &ServiceTarget, path: &Path) -> io::Result<Option<Snapshot>> {
    let mut fields = std::collections::BTreeMap::new();
    if text.len() > evidence::MAX_PROCESS_OUTPUT_BYTES
        || !text.ends_with('\n')
        || text.chars().any(|ch| ch.is_control() && ch != '\n')
    {
        return Err(error(UNAVAILABLE));
    }
    for line in text.lines() {
        let (key, value) = line.split_once('=').ok_or_else(|| error(UNAVAILABLE))?;
        if fields.insert(key, value).is_some() {
            return Err(error(UNAVAILABLE));
        }
    }
    let names = FIELDS.trim_start_matches("--property=").split(',');
    if fields.len() != names.clone().count() || !names.clone().all(|k| fields.contains_key(k)) {
        return Err(error(UNAVAILABLE));
    }
    if fields["Id"] != target.name() || !fields["DropInPaths"].is_empty() {
        return Err(error(CONFLICT));
    }
    if fields["LoadState"] == "not-found"
        && fields["FragmentPath"].is_empty()
        && fields["ActiveState"] == "inactive"
        && fields["MainPID"] == "0"
    {
        return Ok(None);
    }
    if fields["LoadState"] != "loaded" || Some(fields["FragmentPath"]) != path.to_str() {
        return Err(error(CONFLICT));
    }
    let process_data = text
        .lines()
        .filter(|s| {
            !s.starts_with("FragmentPath=")
                && !s.starts_with("DropInPaths=")
                && !s.starts_with("NeedDaemonReload=")
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let process = parse_systemd_observation(
        target,
        ProcessResult::CompletedSuccess,
        process_data.as_bytes(),
    )
    .map_err(|_| error(UNAVAILABLE))?;
    if fields["ActiveState"] == "inactive" && process.pid().is_some() {
        return Err(error(UNAVAILABLE));
    }
    let enabled = match fields["UnitFileState"] {
        "enabled" => true,
        "disabled" => false,
        _ => return Err(error(CONFLICT)),
    };
    let reload = match fields["NeedDaemonReload"] {
        "yes" => true,
        "no" => false,
        _ => return Err(error(UNAVAILABLE)),
    };
    Ok(Some(Snapshot {
        process,
        enabled,
        reload,
        waiting_to_restart: fields["SubState"] == "auto-restart",
    }))
}

struct Unit<'a> {
    target: ServiceTarget,
    file: Definition<'a>,
}

impl Unit<'_> {
    fn inspect(&self) -> io::Result<Option<Snapshot>> {
        let output = systemctl(&["show", "--all", FIELDS, self.target.name()])?;
        parse(&output, &self.target, self.file.path)
    }

    fn current(&self) -> io::Result<Snapshot> {
        let state = self.inspect()?.ok_or_else(|| error(UNLOADED))?;
        if state.reload {
            return Err(error(UNKNOWN));
        }
        Ok(state)
    }

    fn submit(&self, action: &str, before: &Snapshot) -> io::Result<Snapshot> {
        let fresh = self.current()?;
        if &fresh != before {
            return Err(error(TRANSIENT));
        }
        self.file.check()?;
        systemctl(&[action, self.target.name()])?;
        self.current()
    }

    fn set_enabled(&self, before: Snapshot, enabled: bool) -> io::Result<Snapshot> {
        if before.enabled == enabled {
            return Ok(before);
        }
        let after = self.submit(if enabled { "enable" } else { "disable" }, &before)?;
        if after.enabled != enabled {
            return Err(error(UNKNOWN));
        }
        Ok(after)
    }

    fn change(&self, before: Snapshot, action: Action) -> io::Result<Snapshot> {
        let prior = before.process.state();
        let (effect, verb) = match (action, prior) {
            (Action::Start, State::Running) | (Action::Stop, State::Stopped) => return Ok(before),
            (Action::Stop, State::Failed) if before.process.pid().is_none() => return Ok(before),
            // A failing process may already have exited with another start
            // queued by Restart=on-failure. Let users cancel that job.
            (Action::Stop, State::Starting)
                if before.waiting_to_restart && before.process.pid().is_none() =>
            {
                let after = self.submit("stop", &before)?;
                return if after.process.state() == State::Stopped {
                    Ok(after)
                } else {
                    Err(error(UNKNOWN))
                };
            }
            (Action::Stop, State::Running) => (ServiceAction::Stop, "stop"),
            (Action::Restart, State::Running) => (ServiceAction::Restart, "restart"),
            (Action::Start | Action::Restart, State::Stopped | State::Failed) => {
                (ServiceAction::Start, "start")
            }
            _ => return Err(error(TRANSIENT)),
        };
        let fresh = self.current()?;
        let plan = ServiceActionPlan::prepare(&before.process, &fresh.process, effect)
            .map_err(|_| error(TRANSIENT))?;
        self.file.check()?;
        systemctl(&[verb, self.target.name()])?;
        let receipt = ServiceActionReceipt::record(plan, ProcessResult::CompletedSuccess);
        let after = self.current()?;
        if receipt.verify_after(Some(&after.process)) != ActionOutcome::Verified {
            return Err(error(UNKNOWN));
        }
        Ok(after)
    }
}

pub(super) fn control(
    target: ServiceTarget,
    path: &Path,
    executable: &Path,
    action: Action,
    json: bool,
    select: impl FnOnce(&str) -> io::Result<PathBuf>,
) -> io::Result<String> {
    let home = home()?;
    let expected = user_path(&target, &home);
    let Some(file) = Definition::open(path, &expected, executable, action)? else {
        return Ok(if !json && action == Action::Status {
            MISSING.to_owned()
        } else {
            report(&target, State::Unmanaged, false, false, json)
        });
    };
    let selected = select(&file.content)?;
    validate(&file.content, &selected, &home, target.name())?;
    file.check()?;
    let unit = Unit { target, file };
    let first = unit.inspect()?;
    if action == Action::Status {
        if let Some(status) = first {
            return Ok(status.report(json));
        }
        return Ok(report(&unit.target, State::Unknown, false, true, json));
    }
    let before = match first {
        Some(status) if !status.reload => status,
        _ => {
            unit.file.check()?;
            systemctl(&["daemon-reload"])?;
            unit.current()?
        }
    };
    if before.process.state() == State::Unknown {
        return Err(error(TRANSIENT));
    }
    let after = match action {
        Action::Status => unreachable!(),
        Action::Start | Action::Stop | Action::Restart => unit.change(before, action)?,
        Action::Enable | Action::Disable => unit.set_enabled(before, action == Action::Enable)?,
        Action::Uninstall => {
            let stopped = unit.change(before, Action::Stop)?;
            let disabled = unit.set_enabled(stopped, false)?;
            if disabled != unit.current()?
                || disabled.enabled
                || !matches!(disabled.process.state(), State::Stopped | State::Failed)
                || disabled.process.pid().is_some()
            {
                return Err(error(UNKNOWN));
            }
            unit.file.remove()?;
            systemctl(&["daemon-reload"])?;
            if unit.file.path.try_exists()? || unit.inspect()?.is_some() {
                return Err(error(UNKNOWN));
            }
            return Ok(report(&unit.target, State::Unmanaged, false, false, json));
        }
    };
    Ok(after.report(json))
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIT: &str = "soulsteads-router.service";
    const EXEC: &str = "/home/me/my router";
    const CONFIG: &str = "/home/me/config $a 50%.yaml";

    #[test]
    fn empty_config_home_selects_the_same_user_directory_as_an_unset_value() {
        let home = Path::new("/home/me");
        let default = home.join(".config");
        assert_eq!(config_home(home, None), default);
        assert_eq!(config_home(home, Some("".into())), default);
        for path in ["/home/me/custom config", "relative", " "] {
            // Non-empty paths still go through the normal definition checks.
            assert_eq!(config_home(home, Some(path.into())), Path::new(path));
        }
    }

    #[test]
    fn discovery_reads_only_literal_arguments_from_the_selected_product() {
        let args = [
            "web",
            "--web-settings",
            CONFIG,
            "quotes \"and\" a \\ slash",
            "",
        ];
        let command = systemd_literal::systemd_exec_start(EXEC, &args).unwrap();
        assert_eq!(literal_arguments(&command, Path::new(EXEC)).unwrap(), args);
        assert!(literal_arguments(&command, Path::new("/home/me/other")).is_err());
        for bad in [
            command.replace("%%", "%h"),
            command.replace("$$", "$"),
            command.replace("\"web\"", "web"),
            format!("{command} \";\""),
            format!("{command} \"unterminated"),
            format!("{command} \"invalid\\n\""),
            format!("{command} ; /bin/other"),
        ] {
            assert!(literal_arguments(&bad, Path::new(EXEC)).is_err());
        }
    }

    #[test]
    fn router_pre_start_must_check_the_same_literal_path_once() {
        let exe = systemd_literal::systemd_argument(EXEC).unwrap();
        let config = systemd_literal::systemd_argument(CONFIG).unwrap();
        let contents=format!("[Unit]\nDescription=Router\n[Service]\nExecStartPre={exe} --check-config {config}\nExecStart={exe} {config}\n[Install]\nWantedBy=default.target\n");
        let check = |text: &str, name: &str| {
            validate(text, Path::new(EXEC), Path::new("/home/me"), name).map(|_| ())
        };
        check(&contents, UNIT).unwrap();
        assert!(check(&contents, "soulsteads-workboard.service").is_err());
        for bad in [
            contents.replacen(&config, "\"/other\"", 1),
            contents.replace(&config, "\"/other\" --another"),
            contents.replace(&config, "\"relative\""),
            contents.replace(&config, "\"/foo/%h\""),
            contents.replace(&config, "\"/foo/$var\""),
            contents.replace("--check-config", "--another"),
            contents.replacen(&exe, "\"/other\"", 1),
            contents.replace("ExecStartPre", "ExecStop"),
            contents.replace("[Install]", "[Install]\nAlso=unrelated.service"),
            contents.replace("[Service]", "[Service]\nUser=root"),
            contents.replace("[Service]", "[Service]\nExecStart=/bin/true"),
            contents.replace("ExecStart=", "ExecStartPre=/usr/bin/true\nExecStart="),
        ] {
            assert!(check(&bad, UNIT).is_err());
        }
    }

    #[test]
    fn accepts_only_product_rendered_executables_and_literal_user_install_targets() {
        let home = Path::new("/home/me");
        let exec = home.join(".soulsteads/bin/soulsteads-agent-gateway");
        let body="[Unit]\nAfter=network.target\n[Service]\nExecStart=\"%h/.soulsteads/bin/soulsteads-agent-gateway\" \"%d/gateway.json\"\n[Install]\nWantedBy=default.target\n";
        let check = |text: &str, exe: &Path| {
            validate(text, exe, home, "soulsteads-agent-gateway.service").map(|_| ())
        };
        check(body, &exec).unwrap();
        assert!(check(body, Path::new("/other/bin/soulsteads-agent-gateway")).is_err());
        for bad in [
            body.replace("gateway\"", "gateway.other\""),
            body.replace("gateway.json\"", "gateway.json\" ; /bin/other"),
            body.replace("default.target", "multi-user.target"),
            body.replace("[Service]", "[Service]\nExecStartPost=/bin/other"),
            body.replace("[Unit]", "[Unit]\nOnFailure=other.service"),
            body.replace("[Service]", "[Service]\nEnvironment=foo\\"),
        ] {
            assert!(check(&bad, &exec).is_err());
        }
    }

    #[test]
    fn reject_ambiguous_loader_or_override_evidence() {
        let target = ServiceTarget::systemd(ServiceScope::User, UNIT).unwrap();
        let path = Path::new("/home/me/.config/systemd/user/soulsteads-router.service");
        let sample=format!("MainPID=0\nId={UNIT}\nLoadState=loaded\nActiveState=inactive\nSubState=dead\nFragmentPath={}\nDropInPaths=\nUnitFileState=disabled\nNeedDaemonReload=no\nInvocationID=\n",path.display());
        let read = |text: &str| parse(text, &target, path);
        assert_eq!(
            read(&sample).unwrap().unwrap().process.state(),
            State::Stopped
        );
        assert!(
            read(&sample.replace("Reload=no", "Reload=yes"))
                .unwrap()
                .unwrap()
                .reload
        );
        for bad in [
            sample.replace("Id=soulsteads", "Id=other"),
            sample.replace("/home/me", "/etc"),
            sample.replace("DropInPaths=", "DropInPaths=/tmp/x.conf"),
            sample.replace("Reload=no", "Reload=maybe"),
            sample.replace("State=disabled", "State=masked"),
            sample.replace("MainPID=0", "MainPID=4"),
            sample.replace("MainPID=0", "MainPID=0\nMainPID=0"),
            sample.replace("LoadState=loaded", "LoadState=error"),
            sample.replace("InvocationID=", "Environment=PRIVATE_VALUE"),
        ] {
            assert!(!read(&bad)
                .unwrap_err()
                .to_string()
                .contains("PRIVATE_VALUE"));
        }
    }
}
