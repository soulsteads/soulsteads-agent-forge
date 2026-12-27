//! Common CLI input. Secrets enter only through an owner-private file, a
//! bounded stdin stream, or a hidden terminal prompt. No connection URL.
#![forbid(unsafe_code)]
use crate::{
    config_postgres::PostgresProfile,
    config_store::{valid_scope, Backend, Error, Intent, Plan, Status},
    strict_json,
};
use clap::{Args, Subcommand};
use rustix::fs::OFlags;
use std::{
    fs::{self, OpenOptions},
    io::{self, IsTerminal, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const MAX_INPUT: usize = 128 * 1024;

#[derive(Args)]
pub struct StorageArgs {
    /// Print machine-readable output. Credentials are never included.
    #[arg(long, global = true)]
    pub json: bool,
    /// Apply the exact reviewed change. Omit for a read-only preview.
    #[arg(long = "confirm", value_name = "REVIEW", global = true)]
    pub confirmation: Option<String>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Show local settings status without contacting a shared database.
    Status,
    /// Save the current settings locally and disconnect any shared database.
    Sqlite,
    /// Connect over verified TLS. Join a scope or initialize it if empty.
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
    #[arg(long, default_value = "default")]
    pub scope: String,
    /// Read a private JSON connection profile from a mode-0600 file.
    #[arg(long,conflicts_with_all=["profile_stdin","host","database","ca_cert","password_stdin","port"])]
    pub profile: Option<PathBuf>,
    /// Read a complete JSON profile from stdin.
    #[arg(long,conflicts_with_all=["host","database","ca_cert","password_stdin","port"])]
    pub profile_stdin: bool,
    /// PostgreSQL hostname or IP in the server certificate.
    #[arg(long,requires="database",required_unless_present_any=["profile","profile_stdin"])]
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

impl PostgresArgs {
    fn connection(&self) -> Result<Intent, Error> {
        if !valid_scope(&self.scope) {
            return Err(Error::Invalid);
        }
        let profile = if let Some(path) = &self.profile {
            from_profile(&read_file(path, true)?)?
        } else if self.profile_stdin {
            from_profile(&stdin_bytes()?)?
        } else {
            let host = self.host.clone().ok_or(Error::Invalid)?;
            let database = self.database.clone().ok_or(Error::Invalid)?;
            let ca_pem = self
                .ca_cert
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
                port: self.port.unwrap_or(5432),
                password,
                ca_pem,
            }
        };
        profile.validate()?;
        Ok(Intent::Connect {
            scope: self.scope.clone(),
            profile,
        })
    }
}

impl StorageArgs {
    pub fn request(&self) -> Result<Option<Intent>, Error> {
        match &self.command {
            Command::Status if self.confirmation.is_some() => Err(Error::Invalid),
            Command::Status => Ok(None),
            Command::Sqlite => Ok(Some(Intent::Local {})),
            Command::Postgres(args) => args.connection().map(Some),
            Command::Sync => Ok(Some(Intent::Sync {})),
            Command::Pull => Ok(Some(Intent::Pull {})),
            Command::Publish => Ok(Some(Intent::Publish {})),
        }
    }
}

pub fn status_text(status: &Status) -> String {
    let where_saved = match status.backend {
        Backend::Sqlite if status.revision == 0 => "Local settings · SQLite available".into(),
        Backend::Sqlite => "SQLite · this installation".into(),
        Backend::Postgresql => format!(
            "PostgreSQL · {}:{}/{} · scope {} · shared revision {}",
            status.host.as_deref().unwrap_or(""),
            status.port.unwrap_or_default(),
            status.database.as_deref().unwrap_or(""),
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
        "{} · {} portable settings\n{}\n{}",
        status.product, status.fields, where_saved, hint
    )
}

pub fn review_text(plan: &Plan) -> String {
    let action = match plan.action.as_str() {
        "local" => "Save this installation's settings in SQLite. Disconnect any shared profile.",
        "reset" => "Replace the previous local copy with the current fields in SQLite and disconnect any shared profile. Shared settings stay unchanged.",
        "create" => "Create a shared profile from this installation's settings.",
        "join" => "Use the existing shared profile on this installation.",
        "pull" => "Restore settings from the stored copy.",
        "publish" => "Replace the stored copy with this installation's settings.",
        _ => "Synchronize changed settings.",
    };
    let mut text = format!(
        "{action}\nScope {} · {} local changes · {} stored changes",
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
    text.push_str(&format!(
        "\nReview only. Repeat with --confirm {}",
        plan.confirmation
    ));
    text
}
