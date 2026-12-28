//! Per-product SQLite settings. Only an already admitted private state root is
//! accepted. A new database is published as a whole, without replacing a file.
#![forbid(unsafe_code)]

use crate::{
    database::{Database, Driver, Error, Operation, Record, MAX_DOCUMENT},
    product_settings::Product,
};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use rustix::fs::{flock, FlockOperation, OFlags};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

const IDENTITY: &str = "CREATE TABLE settings_identity (id INTEGER PRIMARY KEY CHECK(id=1), product TEXT NOT NULL, version INTEGER NOT NULL) STRICT";
const RECORDS: &str = "CREATE TABLE settings (scope TEXT PRIMARY KEY, revision INTEGER NOT NULL CHECK(revision>0), document TEXT NOT NULL) STRICT, WITHOUT ROWID";
const FILE_LIMIT: u64 = 128 * 1024 * 1024;
const PROFILE_LIMIT: usize = 128 * 1024;

fn app_id(product: Product) -> i64 {
    // Match the neutral storage contract for existing product allocations.
    0x5353_0000
        | match product {
            Product::Workboard => 1,
            Product::Skillstore => 2,
            Product::Messaging => 3,
            Product::Home => 4,
            Product::Router => 5,
            Product::Gateway => 6,
            Product::Harness => 7,
            Product::Forge => 8,
            Product::Manager => 9,
            Product::Computer => 10,
            Product::Acp => 11,
            Product::ChatConnector => 12,
        }
}

type Identity = (u64, u64);
fn identity(meta: &fs::Metadata) -> Identity {
    (meta.dev(), meta.ino())
}
fn uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

pub(crate) fn check_root(root: &Path) -> Result<Identity, Error> {
    if !root.is_absolute()
        || root.parent().is_none()
        || root
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err(Error::Unsafe);
    }
    for path in root.ancestors() {
        let meta = fs::symlink_metadata(path).map_err(|_| Error::Unsafe)?;
        let owned = meta.uid() == uid();
        // A system-owned sticky temporary directory may contain an owner-only
        // temporary root. No other writable ancestor is admitted.
        let sticky = meta.uid() == 0 && meta.mode() & 0o1000 != 0;
        if !meta.is_dir()
            || (!owned && meta.uid() != 0)
            || (path == root && (!owned || meta.mode() & 0o7777 != 0o700))
            || (meta.mode() & 0o022 != 0 && !sticky)
        {
            return Err(Error::Unsafe);
        }
    }
    Ok(identity(
        &fs::symlink_metadata(root).map_err(|_| Error::Unsafe)?,
    ))
}

fn private(meta: &fs::Metadata) -> Result<Identity, Error> {
    if !meta.is_file()
        || meta.uid() != uid()
        || meta.nlink() != 1
        || meta.mode() & 0o7777 != 0o600
        || meta.len() > FILE_LIMIT
    {
        return Err(Error::Unsafe);
    }
    Ok(identity(meta))
}

fn file_id(path: &Path) -> Result<Option<Identity>, Error> {
    match fs::symlink_metadata(path) {
        Ok(meta) => private(&meta).map(Some),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::Unsafe),
    }
}

fn options() -> OpenOptions {
    let mut opts = OpenOptions::new();
    opts.read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32);
    opts
}

#[derive(Clone)]
pub(crate) struct Local {
    directory: PathBuf,
    root_id: Identity,
    product: Product,
}

/// Open one product's private settings database. No file is created until
/// the first successful write. The driver acquires its own writer lock.
pub fn database(directory: &Path, product: Product) -> Result<Database<'static>, Error> {
    Ok(Local::new(directory, product)?.database())
}

struct Sqlite {
    local: Local,
    // Store::commit holds this across revision checks and shared writes.
    guard: Option<File>,
}

impl Driver for Sqlite {
    fn read<'a>(&'a self, scope: &'a str) -> Operation<'a, Option<Record>> {
        Box::pin(async move { self.local.read(scope) })
    }

    fn compare_and_set<'a>(
        &'a self,
        scope: &'a str,
        expected: Option<i64>,
        document: &'a str,
    ) -> Operation<'a, Record> {
        Box::pin(async move {
            let _guard = self
                .guard
                .is_none()
                .then(|| self.local.lock())
                .transpose()?;
            self.local.write(scope, expected, document)
        })
    }
}

impl Local {
    pub(crate) fn database(&self) -> Database<'static> {
        Database::new(Sqlite {
            local: self.clone(),
            guard: None,
        })
    }
    pub(crate) fn locked_database(&self) -> Result<Database<'static>, Error> {
        Ok(Database::new(Sqlite {
            local: self.clone(),
            guard: Some(self.lock()?),
        }))
    }
    pub(crate) fn new(directory: &Path, product: Product) -> Result<Self, Error> {
        Ok(Self {
            directory: directory.to_owned(),
            root_id: check_root(directory)?,
            product,
        })
    }
    fn verify_root(&self) -> Result<(), Error> {
        if check_root(&self.directory)? != self.root_id {
            return Err(Error::Unsafe);
        }
        Ok(())
    }
    pub(crate) fn root_id(&self) -> Identity {
        self.root_id
    }
    fn path(&self, suffix: &str) -> PathBuf {
        self.directory
            .join(format!("settings-{}{}", self.product, suffix))
    }

    /// Serialize cooperative settings commits only. Preview and status remain
    /// side-effect free, including on a fresh installation.
    fn lock(&self) -> Result<File, Error> {
        self.verify_root()?;
        let path = self.path(".lock");
        file_id(&path)?;
        let handle = options()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(|_| Error::Unsafe)?;
        let id = private(&handle.metadata().map_err(|_| Error::Unsafe)?)?;
        flock(&handle, FlockOperation::NonBlockingLockExclusive).map_err(|_| Error::Conflict)?;
        self.verify_root()?;
        if file_id(&path)? != Some(id) {
            return Err(Error::Unsafe);
        }
        Ok(handle)
    }

    fn credentials(&self, id: Uuid) -> PathBuf {
        self.path(&format!("-{id}.postgres.json"))
    }
    pub(crate) fn load_profile(&self, id: Uuid) -> Result<Vec<u8>, Error> {
        self.verify_root()?;
        let path = self.credentials(id);
        let file = options().open(&path).map_err(|_| Error::Unavailable)?;
        let before = private(&file.metadata().map_err(|_| Error::Unsafe)?)?;
        let mut bytes = Vec::new();
        file.take(PROFILE_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Unavailable)?;
        self.verify_root()?;
        if bytes.len() > PROFILE_LIMIT || file_id(&path)? != Some(before) {
            return Err(Error::Unsafe);
        }
        Ok(bytes)
    }
    pub(crate) fn save_profile(&self, id: Uuid, bytes: &[u8]) -> Result<(), Error> {
        self.verify_root()?;
        if bytes.is_empty() || bytes.len() > PROFILE_LIMIT {
            return Err(Error::Invalid);
        }
        let mut stage = self.stage()?;
        stage.write_all(bytes).map_err(|_| Error::Unavailable)?;
        self.publish(stage, &self.credentials(id))
    }
    pub(crate) fn forget_profile(&self, id: Uuid) -> Result<(), Error> {
        self.verify_root()?;
        let path = self.credentials(id);
        if file_id(&path)?.is_some() {
            fs::remove_file(path).map_err(|_| Error::Unavailable)?;
            self.sync_root()?;
        }
        Ok(())
    }
    fn stage(&self) -> Result<NamedTempFile, Error> {
        let file = NamedTempFile::new_in(&self.directory).map_err(|_| Error::Unavailable)?;
        private(&file.as_file().metadata().map_err(|_| Error::Unsafe)?)?;
        Ok(file)
    }
    fn sync_root(&self) -> Result<(), Error> {
        File::open(&self.directory)
            .and_then(|file| file.sync_all())
            .map_err(|_| Error::Unconfirmed)
    }
    fn publish(&self, stage: NamedTempFile, path: &Path) -> Result<(), Error> {
        self.verify_root()?;
        stage.as_file().sync_all().map_err(|_| Error::Unavailable)?;
        let id = private(&stage.as_file().metadata().map_err(|_| Error::Unsafe)?)?;
        if file_id(stage.path())? != Some(id) {
            return Err(Error::Unsafe);
        }
        stage.persist_noclobber(path).map_err(|err| {
            if err.error.kind() == ErrorKind::AlreadyExists {
                Error::Conflict
            } else {
                Error::Unconfirmed
            }
        })?;
        if file_id(path)? != Some(id) {
            return Err(Error::Unconfirmed);
        }
        self.sync_root()
    }
    fn database_id(&self) -> Result<Option<Identity>, Error> {
        self.verify_root()?;
        let id = file_id(&self.path(".sqlite3"))?;
        if file_id(&self.path(".sqlite3-wal"))?.is_some()
            || file_id(&self.path(".sqlite3-shm"))?.is_some()
            || (file_id(&self.path(".sqlite3-journal"))?.is_some() && id.is_none())
        {
            return Err(Error::Unsafe);
        }
        Ok(id)
    }

    fn verify_schema(&self, db: &Connection) -> Result<(), Error> {
        let version = db
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .map_err(|_| Error::Incompatible)?;
        let application = db
            .query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))
            .map_err(|_| Error::Incompatible)?;
        if version != 1 || application != app_id(self.product) {
            return Err(Error::Incompatible);
        }
        let mut query = db
            .prepare("SELECT substr(sql,1,1024) FROM sqlite_schema ORDER BY name LIMIT 3")
            .map_err(|_| Error::Incompatible)?;
        let sql = query
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|_| Error::Incompatible)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| Error::Incompatible)?;
        if sql != [RECORDS, IDENTITY] {
            return Err(Error::Incompatible);
        }
        let valid = db
            .query_row(
                "SELECT count(*) FROM settings_identity WHERE id=1 AND product=?1 AND version=1",
                [self.product.as_str()],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|_| Error::Incompatible)?;
        if valid != 1 {
            return Err(Error::Incompatible);
        }
        Ok(())
    }

    fn read(&self, instance: &str) -> Result<Option<Record>, Error> {
        let Some(id) = self.database_id()? else {
            return Ok(None);
        };
        let mut db = connect(&self.path(".sqlite3"), false)?;
        let tx = db.transaction().map_err(|_| Error::Unavailable)?;
        self.verify_schema(&tx)?;
        let record = get(&tx, instance)?;
        if self.database_id()? != Some(id) {
            return Err(Error::Unsafe);
        }
        Ok(record)
    }

    /// Caller holds the settings lock for the entire confirmed operation.
    fn write(
        &self,
        instance: &str,
        expected: Option<i64>,
        document: &str,
    ) -> Result<Record, Error> {
        let id = self.database_id()?;
        let stage = if id.is_none() {
            if expected.is_some() {
                return Err(Error::Conflict);
            }
            Some(self.stage()?)
        } else {
            None
        };
        let path = self.path(".sqlite3");
        let mut db = connect(
            stage.as_ref().map_or(path.as_path(), |temp| temp.path()),
            true,
        )?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| Error::Unavailable)?;
        if stage.is_some() {
            tx.execute_batch(IDENTITY).map_err(|_| Error::Unavailable)?;
            tx.execute_batch(RECORDS).map_err(|_| Error::Unavailable)?;
            tx.pragma_update(None, "application_id", app_id(self.product))
                .map_err(|_| Error::Unavailable)?;
            tx.pragma_update(None, "user_version", 1)
                .map_err(|_| Error::Unavailable)?;
            tx.execute(
                "INSERT INTO settings_identity VALUES (1,?1,1)",
                [self.product.as_str()],
            )
            .map_err(|_| Error::Unavailable)?;
        }
        self.verify_schema(&tx)?;
        let previous = get(&tx, instance)?;
        if previous.map(|record| record.revision) != expected {
            return Err(Error::Conflict);
        }
        let revision = expected
            .unwrap_or_default()
            .checked_add(1)
            .ok_or(Error::Incompatible)?;
        let changes = tx.execute(
            "INSERT INTO settings(scope,revision,document) VALUES (?1,?2,?3) ON CONFLICT(scope) DO UPDATE SET revision=excluded.revision,document=excluded.document WHERE settings.revision=?4",
            params![instance,revision,document,expected],
        ).map_err(|_| Error::Unavailable)?;
        let next = Record {
            revision,
            document: document.into(),
        };
        if changes != 1 || get(&tx, instance)?.as_ref() != Some(&next) {
            return Err(Error::Conflict);
        }
        if self.database_id()? != id {
            return Err(Error::Unsafe);
        }
        tx.commit().map_err(|_| Error::Unconfirmed)?;
        drop(db);
        if let Some(stage) = stage {
            self.publish(stage, &path)?;
        } else if self.database_id()? != id {
            return Err(Error::Unconfirmed);
        }
        Ok(next)
    }
}

fn connect(path: &Path, writable: bool) -> Result<Connection, Error> {
    let mode = if writable {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .map_err(|_| Error::Unavailable)?;
    db.busy_timeout(Duration::from_secs(2))
        .map_err(|_| Error::Unavailable)?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA synchronous=EXTRA;",
    )
    .map_err(|_| Error::Unavailable)?;
    let journal: String = db
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .map_err(|_| Error::Incompatible)?;
    if journal != "delete" {
        return Err(Error::Incompatible);
    }
    Ok(db)
}

fn get(db: &Connection, instance: &str) -> Result<Option<Record>, Error> {
    let item = db.query_row(
        "SELECT revision,CASE WHEN length(CAST(document AS BLOB)) BETWEEN 1 AND ?2 THEN document END FROM settings WHERE scope=?1",
        params![instance,MAX_DOCUMENT as i64],
        |row| Ok(Record{revision:row.get(0)?,document:row.get(1)?}),
    ).optional().map_err(|_|Error::Incompatible)?;
    if item.as_ref().is_some_and(|r| r.revision <= 0) {
        return Err(Error::Incompatible);
    }
    Ok(item)
}
