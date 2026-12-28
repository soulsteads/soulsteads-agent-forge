//! Direct per-user LaunchAgent operations. No system or arbitrary domains.
use super::*;
use native::{home, run, Definition};
use std::{
    fs,
    os::unix::fs::{symlink, MetadataExt},
    path::PathBuf,
    thread,
    time::Duration,
};

const LAUNCHCTL: &str = "/bin/launchctl";
const SESSION: &str = "Open a local macOS login session to manage this LaunchAgent.";
const DISABLED: &str = "This LaunchAgent is disabled. Run 'service enable' before starting it.";

fn launch(args: &[&str]) -> io::Result<String> {
    let out = run(LAUNCHCTL, args)?;
    if out.code != Some(0) {
        return Err(error(UNKNOWN));
    }
    Ok(out.text)
}

fn validate_plist(path: &str, label: &str, executable: &str) -> io::Result<()> {
    for (key, expected) in [
        ("Label", Some(label)),
        ("ProgramArguments.0", Some(executable)),
        ("Program", None),
        ("BundleProgram", None),
        ("UserName", None),
    ] {
        let out = run(
            "/usr/bin/plutil",
            &["-extract", key, "raw", "-o", "-", "--", path],
        )?;
        let valid = match expected {
            Some(value) => out.code == Some(0) && out.text.trim_end_matches('\n') == value,
            None => out.code == Some(1),
        };
        if !valid {
            return Err(error(CONFLICT));
        }
    }
    Ok(())
}

fn disabled(text: &str, label: &str) -> io::Result<bool> {
    let prefix = format!("\"{label}\"");
    if !text.trim_start().starts_with("disabled services = {") || !text.trim_end().ends_with('}') {
        return Err(error(SESSION));
    }
    let mut found = None;
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix(&prefix) else {
            continue;
        };
        if found.is_some() {
            return Err(error(SESSION));
        }
        let value = rest
            .trim()
            .strip_prefix("=>")
            .ok_or_else(|| error(SESSION))?
            .trim();
        found = Some(match value {
            "disabled" | "true" => true,
            "enabled" | "false" => false,
            _ => return Err(error(SESSION)),
        });
    }
    Ok(found.unwrap_or(false))
}

#[derive(Debug, PartialEq, Eq)]
struct Loaded {
    state: State,
    pid: Option<u32>,
    runs: Option<u64>,
}

// Inspect only top-level launchctl properties. Arguments and environment
// blocks can look like property names. Never echo manager output.
fn parse(text: &str, job: &str, path: &Path, login_path: &Path, exe: &Path) -> io::Result<Loaded> {
    let mut lines = text.lines();
    if lines.next() != Some(format!("{job} = {{").as_str()) || !text.trim_end().ends_with('}') {
        return Err(error(UNKNOWN));
    }
    let mut fields = std::collections::BTreeMap::new();
    for line in lines {
        let Some(row) = line
            .strip_prefix('\t')
            .filter(|s| !s.starts_with(['\t', ' ']))
        else {
            continue;
        };
        let Some((key, value)) = row.split_once(" = ") else {
            continue;
        };
        if matches!(key, "path" | "program" | "pid" | "runs" | "state")
            && fields.insert(key, value).is_some()
        {
            return Err(error(UNKNOWN));
        }
    }
    let source = fields
        .get("path")
        .map(Path::new)
        .ok_or_else(|| error(CONFLICT))?;
    if (source != path && source != login_path) || fields.get("program").map(Path::new) != Some(exe)
    {
        return Err(error(CONFLICT));
    }
    let pid = fields
        .get("pid")
        .map(|s| s.parse::<u32>())
        .transpose()
        .map_err(|_| error(UNKNOWN))?;
    let runs = fields
        .get("runs")
        .map(|s| s.parse::<u64>())
        .transpose()
        .map_err(|_| error(UNKNOWN))?;
    let state = match (fields.get("state").copied(), pid) {
        (Some("running"), Some(1..)) => State::Running,
        (Some("waiting" | "not running" | "exited"), None) => State::Stopped,
        (Some("spawn scheduled" | "starting" | "throttled"), _) => State::Starting,
        (Some("terminating" | "stopping"), _) => State::Stopping,
        _ => State::Unknown,
    };
    Ok(Loaded { state, pid, runs })
}

struct Job<'a> {
    file: Definition<'a>,
    executable: &'a Path,
    target: ServiceTarget,
    domain: String,
    job: String,
    login_path: PathBuf,
}

impl Job<'_> {
    fn loaded(&self) -> io::Result<Option<Loaded>> {
        let out = run(LAUNCHCTL, &["print", &self.job])?;
        match out.code {
            Some(0) => parse(
                &out.text,
                &self.job,
                self.file.path,
                &self.login_path,
                self.executable,
            )
            .map(Some),
            // launchctl's service-not-found result, after confirming the GUI domain.
            Some(113 | 3) => Ok(None),
            _ => Err(error(SESSION)),
        }
    }
    fn denied(&self) -> io::Result<bool> {
        let text = launch(&["print-disabled", &self.domain]).map_err(|_| error(SESSION))?;
        disabled(&text, self.target.name())
    }
    // Messaging stages its file outside the automatic login directory.
    // An explicit enable can register that file without publishing a copy.
    fn registered(&self) -> io::Result<bool> {
        if self.file.path == self.login_path {
            return Ok(true);
        }
        match fs::symlink_metadata(&self.login_path) {
            Ok(meta)
                if meta.is_symlink()
                    && meta.uid() == rustix::process::geteuid().as_raw()
                    && fs::read_link(&self.login_path)? == self.file.path =>
            {
                Ok(true)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            _ => Err(error(CONFLICT)),
        }
    }
    fn set_enabled(&self, enabled: bool) -> io::Result<()> {
        let linked = self.registered()?;
        if enabled && !linked {
            let dir = self.login_path.parent().ok_or_else(|| error(CONFLICT))?;
            fs::create_dir_all(dir)?;
            let meta = fs::symlink_metadata(dir)?;
            if !meta.is_dir()
                || fs::canonicalize(dir)? != dir
                || meta.uid() != rustix::process::geteuid().as_raw()
                || meta.mode() & 0o022 != 0
            {
                return Err(error(CONFLICT));
            }
            symlink(self.file.path, &self.login_path)?;
        }
        if self.denied()? == enabled {
            launch(&[if enabled { "enable" } else { "disable" }, &self.job])?;
        }
        if (self.registered()? && !self.denied()?) != enabled {
            return Err(error(UNKNOWN));
        }
        Ok(())
    }
    fn start(&self, previous: Option<&Loaded>, restart: bool) -> io::Result<()> {
        if !restart && previous.is_some_and(|p| p.state == State::Running) {
            return Ok(());
        }
        if self.denied()? {
            return Err(error(DISABLED));
        }
        if let Some(prior) = previous {
            match prior.state {
                State::Running => launch(&["kickstart", "-k", &self.job])?,
                State::Stopped => launch(&["kickstart", &self.job])?,
                _ => return Err(error(UNKNOWN)),
            };
        } else {
            let source = self.file.path.to_str().ok_or_else(|| error(CONFLICT))?;
            launch(&["bootstrap", &self.domain, source])?;
        }
        for _ in 0..20 {
            if let Some(now) = self.loaded()? {
                if now.state == State::Running
                    && previous.is_none_or(|p| {
                        p.state != State::Running
                            || (p.pid != now.pid
                                && p.runs.zip(now.runs).is_some_and(|(a, b)| b > a))
                    })
                {
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(error(UNKNOWN))
    }
    fn stop(&self, loaded: bool) -> io::Result<()> {
        if !loaded {
            return Ok(());
        }
        launch(&["bootout", &self.job])?;
        for _ in 0..20 {
            if self.loaded()?.is_none() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(error(UNKNOWN))
    }
}

pub(super) fn control(
    label: &str,
    path: &Path,
    executable: &Path,
    action: Action,
    json: bool,
) -> io::Result<String> {
    let target = ServiceTarget::launchd(ServiceScope::User, label).map_err(|_| error(CONFLICT))?;
    let library = home()?.join("Library");
    let name = format!("{label}.plist");
    let login_path = library.join("LaunchAgents").join(&name);
    let expected = if label == "org.soulsteads.messaging" {
        library
            .join("Application Support/Soulsteads Messaging")
            .join(&name)
    } else {
        login_path.clone()
    };
    let Some(file) = Definition::open(path, &expected, executable, action)? else {
        return Ok(if !json && action == Action::Status {
            MISSING.to_owned()
        } else {
            report(&target, State::Unmanaged, false, false, json)
        });
    };
    validate_plist(
        path.to_str().ok_or_else(|| error(CONFLICT))?,
        label,
        executable.to_str().ok_or_else(|| error(CONFLICT))?,
    )?;
    let domain = format!("gui/{}", rustix::process::geteuid().as_raw());
    let job = Job {
        file,
        executable,
        target,
        job: format!("{domain}/{label}"),
        domain,
        login_path,
    };
    let enabled = !job.denied()? && job.registered()?;
    let previous = job.loaded()?;
    if action == Action::Status {
        return Ok(report(
            &job.target,
            previous.map_or(State::Stopped, |p| p.state),
            enabled,
            false,
            json,
        ));
    }
    job.file.check()?;
    if job.loaded()? != previous {
        return Err(error(UNKNOWN));
    }
    match action {
        Action::Status => unreachable!(),
        Action::Start | Action::Restart => {
            job.start(previous.as_ref(), action == Action::Restart)?
        }
        Action::Enable | Action::Disable => job.set_enabled(action == Action::Enable)?,
        Action::Stop | Action::Uninstall => {
            job.stop(previous.is_some())?;
            if action == Action::Uninstall {
                if job.file.path != job.login_path && job.registered()? {
                    fs::remove_file(&job.login_path)?;
                }
                job.file.remove()?;
                return Ok(report(&job.target, State::Unmanaged, false, false, json));
            }
        }
    }
    let after = job.loaded()?.map_or(State::Stopped, |p| p.state);
    Ok(report(
        &job.target,
        after,
        !job.denied()? && job.registered()?,
        false,
        json,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launchd_disabled_override_is_label_specific() {
        let label = "org.soulsteads.workboard";
        assert!(disabled(
            "disabled services = {\n\t\"org.soulsteads.workboard\" => disabled\n}\n",
            label
        )
        .unwrap());
        assert!(!disabled(
            "disabled services = {\n\t\"org.soulsteads.workboard.other\" => true\n}\n",
            label
        )
        .unwrap());
        assert!(disabled("no such domain", label).is_err());
    }

    #[test]
    fn require_exact_label_path_and_program_in_a_launchd_job() {
        let expected = "gui/501/org.soulsteads.router";
        let fixture=format!("{expected} = {{\n\tpath = /Users/a/test.plist\n\tstate = running\n\tprogram = /bin/router\n\targuments = {{\n\t\tpid = 1234\n\t}}\n\tpid = 872\n\truns = 9\n}}\n");
        let file = Path::new("/Users/a/test.plist");
        let read = |text: &str| parse(text, expected, file, file, Path::new("/bin/router"));
        let running = read(&fixture).unwrap();
        assert_eq!(running.state, State::Running);
        assert_eq!(running.pid, Some(872));
        assert_eq!(running.runs, Some(9));
        for bad in [
            fixture.replace("gui/501", "system"),
            fixture.replace("/bin/router", "/bin/other"),
            fixture.replace("test.plist", "foreign.plist"),
            fixture.replace("\tpid = 872", "\tpid = 872\n\tpid = 696"),
        ] {
            assert!(read(&bad).is_err());
        }
        assert_eq!(
            read(&fixture.replace("\tpid = 872\n", "")).unwrap().state,
            State::Unknown
        );
    }
}
