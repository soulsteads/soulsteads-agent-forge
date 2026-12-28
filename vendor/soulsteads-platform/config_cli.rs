//! Common CLI input. Secrets enter only through an owner-private file, a
//! bounded stdin stream, or a hidden terminal prompt. No connection URL.
#![forbid(unsafe_code)]
use crate::{
    config_postgres::{self, PostgresProfile},
    config_store::{valid_scope, Backend, Error, Intent, Plan, Status},
    product_settings::Product,
    strict_json,
};
use clap::{Args, Subcommand};
use rustix::fs::OFlags;
use std::{
    fs::{self, OpenOptions},
    io::{self, BufRead, IsTerminal, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const MAX_INPUT: usize = 128 * 1024;

#[derive(Args)]
pub struct StorageArgs {
    /// Print machine-readable output. Credentials are never included.
    #[arg(long, global = true)]
    pub json: bool,
    /// Apply an exact prior review without an interactive prompt.
    #[arg(long = "confirm", value_name = "REVIEW", global = true)]
    pub confirmation: Option<String>,
    /// Only print the review, even in an interactive terminal.
    #[arg(long, global = true, conflicts_with = "confirmation")]
    pub preview: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Show local settings status without contacting a shared database.
    Status,
    /// Save the current settings locally and disconnect any shared database.
    Sqlite,
    /// Connect over verified TLS. Run without flags for interactive setup.
    Postgres(PostgresArgs),
    /// Merge changes since this installation last synchronized.
    Sync,
    /// Use the stored settings, replacing this installation's changes.
    Pull,
    /// Use this installation's settings, replacing the stored copy.
    Publish,
}

#[derive(Args)]
pub struct PostgresArgs {
    /// Name shared by installations of this product.
    #[arg(long)]
    pub scope: Option<String>,
    /// Read a private JSON connection profile from a mode-0600 file.
    #[arg(long,conflicts_with_all=["profile_stdin","host","database","ca_cert","password_stdin","port"])]
    pub profile: Option<PathBuf>,
    /// Read a complete JSON profile from stdin.
    #[arg(long,conflicts_with_all=["host","database","ca_cert","password_stdin","port"])]
    pub profile_stdin: bool,
    /// PostgreSQL hostname or IP in the server certificate.
    #[arg(long, requires = "database")]
    pub host: Option<String>,
    /// Dedicated settings database.
    #[arg(long, requires = "host")]
    pub database: Option<String>,
    /// PostgreSQL port. Defaults to 5432.
    #[arg(long)]
    pub port: Option<u16>,
    /// Trust this PEM certificate authority instead of public roots.
    #[arg(long)]
    pub ca_cert: Option<PathBuf>,
    /// Read the database password from stdin instead of a hidden prompt.
    #[arg(long)]
    pub password_stdin: bool,
}

fn bounded(input: impl Read) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    input
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Unavailable)?;
    if bytes.is_empty() || bytes.len() > MAX_INPUT {
        return Err(Error::Invalid);
    }
    Ok(bytes)
}

fn read_file(path: &Path, private: bool) -> Result<Vec<u8>, Error> {
    let before = fs::symlink_metadata(path).map_err(|_| Error::Unavailable)?;
    if !before.is_file()
        || before.len() > MAX_INPUT as u64
        || (private
            && (before.nlink() != 1
                || before.mode() & 0o7777 != 0o600
                || before.uid() != rustix::process::geteuid().as_raw()))
    {
        return Err(Error::Unsafe);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32)
        .open(path)
        .map_err(|_| Error::Unsafe)?;
    let check = |meta: &fs::Metadata| {
        before.dev() == meta.dev()
            && before.ino() == meta.ino()
            && before.mode() == meta.mode()
            && before.uid() == meta.uid()
            && before.nlink() == meta.nlink()
            && before.len() == meta.len()
            && before.ctime() == meta.ctime()
            && before.ctime_nsec() == meta.ctime_nsec()
    };
    if !check(&file.metadata().map_err(|_| Error::Unsafe)?) {
        return Err(Error::Unsafe);
    }
    let bytes = bounded(file)?;
    if !check(&fs::symlink_metadata(path).map_err(|_| Error::Unsafe)?) {
        return Err(Error::Unsafe);
    }
    Ok(bytes)
}

fn from_profile(bytes: &[u8]) -> Result<PostgresProfile, Error> {
    let raw = strict_json::parse_object(bytes).map_err(|_| Error::Invalid)?;
    serde_json::from_value(serde_json::Value::Object(raw.into_map())).map_err(|_| Error::Invalid)
}

fn stdin_bytes() -> Result<Vec<u8>, Error> {
    if io::stdin().is_terminal() {
        return Err(Error::Invalid);
    }
    bounded(io::stdin().lock())
}

fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn prompt(label: &str, fallback: &str) -> Result<String, Error> {
    let mut stdout = io::stdout().lock();
    write!(stdout, "{label} ").map_err(|_| Error::Unavailable)?;
    stdout.flush().map_err(|_| Error::Unavailable)?;
    drop(stdout);
    let mut line = String::new();
    io::stdin()
        .lock()
        .take(4097)
        .read_line(&mut line)
        .map_err(|_| Error::Unavailable)?;
    if line.len() > 4096 || !line.ends_with('\n') {
        return Err(Error::Invalid);
    }
    let value = line.trim();
    if value.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    Ok(if value.is_empty() { fallback } else { value }.to_owned())
}

fn ask_valid(
    label: &str,
    fallback: &str,
    valid: impl Fn(&str) -> bool,
    hint: &str,
) -> Result<String, Error> {
    loop {
        let input = prompt(label, fallback)?;
        if valid(&input) {
            return Ok(input);
        }
        println!("{hint}");
    }
}

impl PostgresArgs {
    fn connection(&self, guided: Option<Product>) -> Result<Intent, Error> {
        let mut scope = self.scope.clone().unwrap_or_else(|| "default".into());
        if !valid_scope(&scope) {
            return Err(Error::Invalid);
        }
        let profile = if let Some(path) = &self.profile {
            from_profile(&read_file(path, true)?)?
        } else if self.profile_stdin {
            from_profile(&stdin_bytes()?)?
        } else {
            let mut port = self.port.unwrap_or(5432);
            let mut certificate = self.ca_cert.clone();
            let (host, database) = if let (Some(host), Some(database)) =
                (&self.host, &self.database)
            {
                (host.clone(), database.clone())
            } else {
                let product = guided
                    .filter(|_| !self.password_stdin)
                    .ok_or(Error::Invalid)?;
                println!("Connect {product} to PostgreSQL over TLS");
                println!("Use the same server, database and scope on each installation.");
                println!("Database role  {}", config_postgres::role(product));
                let host = ask_valid(
                    "Database host",
                    "",
                    config_postgres::valid_host,
                    "Enter a hostname or IP address without a port or URL.",
                )?;
                if self.port.is_none() {
                    port = ask_valid(
                        "Port [5432]",
                        "5432",
                        |s| s.parse::<u16>().is_ok_and(|p| p > 0),
                        "Use a port from 1 through 65535.",
                    )?
                    .parse()
                    .map_err(|_| Error::Invalid)?;
                }
                let database = ask_valid(
                        "Database name [soulsteads]",
                        "soulsteads",
                        config_postgres::identifier,
                        "Start with a lowercase letter. Use up to 63 lowercase letters, digits or underscores.",
                    )?;
                if self.scope.is_none() {
                    scope = ask_valid(
                            "Shared scope [default]",
                            "default",
                            valid_scope,
                            "Start with a letter or digit. Use up to 64 letters, digits, dots, hyphens or underscores.",
                        )?;
                }
                if certificate.is_none() {
                    let path = prompt("Private CA certificate [Enter for public roots]", "")?;
                    if !path.is_empty() {
                        certificate = Some(path.into());
                    }
                }
                (host, database)
            };
            if !valid_scope(&scope) || !config_postgres::valid_destination(&host, port, &database) {
                return Err(Error::Invalid);
            }
            let ca_pem = certificate
                .as_deref()
                .map(|path| String::from_utf8(read_file(path, false)?).map_err(|_| Error::Invalid))
                .transpose()?;
            let password = if self.password_stdin {
                let bytes = stdin_bytes()?;
                let text = String::from_utf8(bytes).map_err(|_| Error::Invalid)?;
                text.strip_suffix("\r\n")
                    .or_else(|| text.strip_suffix('\n'))
                    .unwrap_or(&text)
                    .to_owned()
            } else if io::stdin().is_terminal() {
                rpassword::prompt_password("PostgreSQL password (hidden): ")
                    .map_err(|_| Error::Unavailable)?
            } else {
                return Err(Error::Invalid);
            };
            PostgresProfile {
                host,
                database,
                port,
                password,
                ca_pem,
            }
        };
        profile.validate()?;
        Ok(Intent::Connect { scope, profile })
    }
}

/// Products retain control of locking and publication. Report means print
/// the supplied text and return successfully without touching either copy.
pub enum Decision {
    Apply,
    Report(String),
}

impl StorageArgs {
    pub fn request(&self) -> Result<Option<Intent>, Error> {
        self.read_request(None)
    }

    /// With no flags, a terminal user can enter a connection and confirm
    /// the resulting plan in the same process. Never prompt a pipeline.
    pub fn request_for(&self, product: Product) -> Result<Option<Intent>, Error> {
        let guided = !self.json && self.confirmation.is_none() && interactive();
        self.read_request(guided.then_some(product))
    }

    fn read_request(&self, guided: Option<Product>) -> Result<Option<Intent>, Error> {
        match &self.command {
            Command::Status if self.confirmation.is_some() || self.preview => Err(Error::Invalid),
            Command::Status => Ok(None),
            Command::Sqlite => Ok(Some(Intent::Local {})),
            Command::Postgres(args) => args.connection(guided).map(Some),
            Command::Sync => Ok(Some(Intent::Sync {})),
            Command::Pull => Ok(Some(Intent::Pull {})),
            Command::Publish => Ok(Some(Intent::Publish {})),
        }
    }

    /// Use the product-bound review. Never accept the user's response in
    /// place of rechecking the product and database revisions at commit.
    pub fn decision(&self, plan: &Plan, context: &str) -> Result<Decision, Error> {
        if let Some(confirmation) = &self.confirmation {
            if self.preview || confirmation.is_empty() || *confirmation != plan.confirmation {
                return Err(Error::Conflict);
            }
            return Ok(Decision::Apply);
        }
        if self.json {
            let output = serde_json::to_string(plan).map_err(|_| Error::Invalid)?;
            return Ok(Decision::Report(output));
        }
        let mut summary = review_summary(plan);
        if !context.is_empty() {
            summary.push('\n');
            summary.push_str(context);
        }
        if self.preview || !interactive() {
            return Ok(Decision::Report(with_receipt(summary, plan)));
        }
        println!("{summary}");
        Ok(response(&prompt(
            "Apply these changes? Type yes to confirm [no]",
            "no",
        )?))
    }
}

fn response(input: &str) -> Decision {
    if input == "yes" {
        Decision::Apply
    } else {
        Decision::Report("Canceled. Settings are unchanged.".to_owned())
    }
}

fn address(host: &str, port: u16, database: &str) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}/{database}")
    } else {
        format!("{host}:{port}/{database}")
    }
}

pub fn status_text(status: &Status) -> String {
    let where_saved = match status.backend {
        Backend::Sqlite if status.revision == 0 => "Local settings · SQLite available".into(),
        Backend::Sqlite => "SQLite · this installation".into(),
        Backend::Postgresql => format!(
            "PostgreSQL · {} · scope {} · shared revision {}",
            address(
                status.host.as_deref().unwrap_or(""),
                status.port.unwrap_or_default(),
                status.database.as_deref().unwrap_or("")
            ),
            status.scope,
            status.shared_revision.unwrap_or_default()
        ),
    };
    let hint = if status.reset_required {
        "The available settings changed. Restore the previous fields or run storage sqlite to review a new local copy. Shared settings stay unchanged."
    } else if status.local_changed {
        "Local settings have changed. Run storage sync to review."
    } else if status.revision == 0 {
        "Choose storage sqlite or storage postgres to save a copy."
    } else {
        "Run storage sync to review any changes."
    };
    format!(
        "{} · {} portable {}\n{}\n{}",
        status.product,
        status.fields,
        if status.fields == 1 {
            "setting"
        } else {
            "settings"
        },
        where_saved,
        hint
    )
}

fn review_summary(plan: &Plan) -> String {
    let action = match plan.action.as_str() {
        "local" => "Save this installation's settings in SQLite. Disconnect any shared profile.",
        "reset" => "Replace the previous local copy with the current fields in SQLite and disconnect any shared profile. Shared settings stay unchanged.",
        "create" => "Create a shared profile from this installation's settings.",
        "join" => "Use the existing shared profile on this installation.",
        "pull" => "Restore settings from the stored copy.",
        "publish" => "Replace the stored copy with this installation's settings.",
        _ => "Synchronize changed settings.",
    };
    let destination = plan.destination.as_ref().map_or_else(
        || "SQLite · this installation".to_owned(),
        |d| {
            format!(
                "PostgreSQL · {} · {}",
                address(&d.host, d.port, &d.database),
                d.role
            )
        },
    );
    let mut text = format!(
        "{action}\n{destination}\nScope {} · {} local changes · {} stored changes",
        plan.scope,
        plan.changes.len(),
        plan.stored_changes.len()
    );
    for (destination, changes) in [
        ("This installation", &plan.changes),
        ("Settings store", &plan.stored_changes),
    ] {
        for change in changes {
            let value = serde_json::to_value(&change.value).unwrap_or_default();
            text.push_str(&format!(
                "\n  {destination}  {} = {}",
                change.field, value["value"]
            ));
        }
    }
    text
}

fn with_receipt(mut text: String, plan: &Plan) -> String {
    text.push_str(&format!(
        "\nReview only. Repeat with --confirm {}",
        plan.confirmation
    ));
    text
}

pub fn review_text(plan: &Plan) -> String {
    with_receipt(review_summary(plan), plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_confirmation_applies_a_terminal_review() {
        for input in ["", "no", "y", "Yes", "yes please", "yes\nyes"] {
            assert!(matches!(response(input), Decision::Report(s) if s.starts_with("Canceled.")));
        }
        assert!(matches!(response("yes"), Decision::Apply));
    }
}
