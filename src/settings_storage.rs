//! Reviewed storage of Forge capacity settings. The workflow database and its
//! runtime identity are resolved independently by the normal Forge startup.
pub use crate::config_cli::StorageArgs;
use crate::{
    config_cli::{self, Decision},
    config_file::ConfigFile,
    config_store::{Error as StoreError, Intent, Plan, Status, Store},
    core::{self, Policy},
    product_settings::{
        Change, Constraint, Field, FieldValue, Product, Snapshot, validate_changes,
    },
    settings::*,
};
use serde_json::{Map, Value};
use std::path::Path;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(
        "This home already has a DBOS queue policy. Review a copy with matching queue capacity, or restore these settings to a new Forge home before its first startup."
    )]
    EstablishedQueues,
}

const MAX_CONNECTIONS: &str = "database.max_connections";
const CONNECT_TIMEOUT: &str = "database.connect_timeout_seconds";
const WORK_CONCURRENCY: &str = "dbos.work_concurrency";
const MODEL_CONCURRENCY: &str = "dbos.model_concurrency";
const SERVER_CONCURRENCY: &str = "dbos.server_concurrency";

fn project(policy: &Policy) -> Result<Snapshot, StoreError> {
    let db = &policy.database;
    let dbos = &policy.dbos;
    let model = dbos.model_concurrency.unwrap_or(DEFAULT_MODEL_CONCURRENCY);
    let server = dbos
        .server_concurrency
        .unwrap_or(DEFAULT_SERVER_CONCURRENCY);
    if server > model {
        return Err(StoreError::Incompatible);
    }
    let snapshot = Snapshot {
        fields: [
            (
                MAX_CONNECTIONS,
                "Maximum database connections",
                i64::from(db.max_connections.unwrap_or(DEFAULT_MAX_CONNECTIONS)),
                2,
                100,
            ),
            (
                CONNECT_TIMEOUT,
                "Database connection timeout (seconds)",
                i64::try_from(
                    db.connect_timeout_seconds
                        .unwrap_or(DEFAULT_CONNECT_TIMEOUT_SECONDS),
                )
                .map_err(|_| StoreError::Incompatible)?,
                1,
                300,
            ),
            (
                WORK_CONCURRENCY,
                "Concurrent worker jobs",
                i64::from(dbos.work_concurrency.unwrap_or(DEFAULT_WORK_CONCURRENCY)),
                1,
                i64::from(i32::MAX),
            ),
            (
                MODEL_CONCURRENCY,
                "Concurrent model jobs",
                i64::from(model),
                1,
                i64::from(i32::MAX),
            ),
            (
                SERVER_CONCURRENCY,
                "Concurrent server model jobs",
                i64::from(server),
                1,
                i64::from(i32::MAX),
            ),
        ]
        .into_iter()
        .map(|(id, label, value, min, max)| Field {
            id: id.into(),
            label: label.into(),
            value: FieldValue::Integer(value),
            constraint: Constraint::Integer { min, max },
            restart_required: true,
        })
        .collect(),
    };
    crate::product_settings::validate_snapshot(&snapshot).map_err(|_| StoreError::Incompatible)?;
    Ok(snapshot)
}

fn parse(bytes: &[u8]) -> Result<Map<String, Value>, StoreError> {
    crate::strict_json::parse_object(bytes)
        .map(|object| object.into_map())
        .map_err(|_| StoreError::Incompatible)
}

fn validate(home: &Path, doc: Map<String, Value>) -> Result<(Policy, Snapshot), StoreError> {
    let policy =
        serde_json::from_value(Value::Object(doc)).map_err(|_| StoreError::Incompatible)?;
    core::validate_policy(home, &policy).map_err(|_| StoreError::Incompatible)?;
    let snapshot = project(&policy)?;
    Ok((policy, snapshot))
}

fn candidate(
    home: &Path,
    source: &[u8],
    snapshot: &Snapshot,
    changes: &[Change],
) -> Result<Option<(String, Snapshot)>, StoreError> {
    if changes.is_empty() {
        return Ok(None);
    }
    validate_changes(snapshot, changes).map_err(|_| StoreError::Invalid)?;
    let mut expected = parse(source)?;
    let mut edited = std::str::from_utf8(source)
        .map_err(|_| StoreError::Incompatible)?
        .to_owned();
    for change in changes {
        let (section, key) = change.field.split_once('.').ok_or(StoreError::Invalid)?;
        let FieldValue::Integer(value) = change.value else {
            return Err(StoreError::Invalid);
        };
        let value = Value::from(value);
        expected
            .entry(section)
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or(StoreError::Incompatible)?
            .insert(key.to_owned(), value.clone());
        crate::product_json_fields::put_field(&mut edited, &[section, key], &value)
            .map_err(|_| StoreError::Incompatible)?;
    }
    if edited.len() as u64 > crate::safety::MAX_PRIVATE_BYTES
        || parse(edited.as_bytes())? != expected
    {
        return Err(StoreError::Incompatible);
    }
    let (_, applied) = validate(home, expected)?;
    Ok(Some((edited, applied)))
}

fn load(home: &Path, edit: bool) -> Result<(ConfigFile<'_>, Store, Snapshot), StoreError> {
    let source = ConfigFile::open(home, edit).map_err(|error| {
        if error.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::WOULDBLOCK) {
            StoreError::Conflict
        } else {
            StoreError::Unsafe
        }
    })?;
    let (policy, snapshot) = validate(home, parse(&source.bytes)?)?;
    let store = Store::new(home, Product::Forge, &core::hash(policy.home_id))?;
    Ok((source, store, snapshot))
}

pub(crate) async fn status(home: &Path) -> Result<Status, StoreError> {
    let (_, store, snapshot) = load(home, false)?;
    store.status(&snapshot).await
}

fn check_queue_policy(home: &Path, changes: &[Change]) -> Result<(), Error> {
    if changes
        .iter()
        .any(|change| change.field.starts_with("dbos."))
    {
        // This marker is written by native startup before it establishes queue policy.
        // It stays in the home even when the service configures external state paths.
        let marker = Paths::defaults(home).layout_marker();
        match std::fs::symlink_metadata(marker) {
            Ok(_) => return Err(Error::EstablishedQueues),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(StoreError::Unsafe.into()),
        }
    }
    Ok(())
}

pub(crate) async fn preview(home: &Path, intent: &Intent) -> Result<Plan, Error> {
    let (source, store, snapshot) = load(home, false)?;
    let mut plan = store.preview(&snapshot, intent).await?;
    check_queue_policy(home, &plan.changes)?;
    candidate(home, &source.bytes, &snapshot, &plan.changes)?;
    source.verify().map_err(|_| StoreError::Conflict)?;
    plan.confirmation = source.confirmation(&plan.confirmation);
    Ok(plan)
}

pub(crate) async fn apply(
    home: &Path,
    intent: &Intent,
    review: &str,
    authorized: impl FnOnce() -> bool,
) -> Result<Status, Error> {
    let (source, store, snapshot) = load(home, true)?;
    let plan = store.preview(&snapshot, intent).await?;
    if review != source.confirmation(&plan.confirmation) {
        return Err(StoreError::Conflict.into());
    }
    check_queue_policy(home, &plan.changes)?;
    let candidate = candidate(home, &source.bytes, &snapshot, &plan.changes)?;
    let staged = candidate
        .as_ref()
        .map(|(bytes, _)| source.stage(bytes.as_bytes()))
        .transpose()
        .map_err(|_| StoreError::Unavailable)?;
    source.verify().map_err(|_| StoreError::Conflict)?;
    if !authorized() {
        return Err(StoreError::Unsafe.into());
    }
    store.commit(&snapshot, intent, &plan.confirmation).await?;
    if let Some(staged) = staged {
        staged.publish().map_err(|_| StoreError::Unconfirmed)?;
    } else {
        source.verify().map_err(|_| StoreError::Unconfirmed)?;
    }
    let effective = candidate.as_ref().map_or(&snapshot, |(_, applied)| applied);
    store
        .status(effective)
        .await
        .map_err(|_| Error::from(StoreError::Unconfirmed))
}

pub async fn cli(home: &Path, args: StorageArgs) -> anyhow::Result<()> {
    let Some(intent) = args.request_for(Product::Forge).map_err(Error::from)? else {
        let result = status(home).await.map_err(Error::from)?;
        if args.json {
            println!("{}", serde_json::to_string_pretty(&result)?);
        } else {
            println!("{}", config_cli::status_text(&result));
        }
        return Ok(());
    };

    let plan = preview(home, &intent).await?;
    match args
        .decision(
            &plan,
            "Forge activates saved settings after an operator restart.",
        )
        .map_err(Error::from)?
    {
        Decision::Report(report) => println!("{report}"),
        Decision::Apply => {
            let result = apply(home, &intent, &plan.confirmation, || true).await?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{}", config_cli::status_text(&result));
                if !plan.changes.is_empty() {
                    println!("Restart Forge to activate the values staged in config.json.");
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[tokio::test]
    async fn exact_reviews_preserve_private_fields_and_refuse_replaced_policy() {
        let home = tempfile::tempdir().unwrap();
        core::init(home.path()).unwrap();
        let path = config_file(home.path());
        let original = fs::read_to_string(&path).unwrap();
        let local = Intent::Local {};
        let reviewed = preview(home.path(), &local).await.unwrap();
        assert_eq!(status(home.path()).await.unwrap().revision, 0);
        let replacement = home.path().join("replacement");
        crate::safety::write_new(&replacement, original.as_bytes()).unwrap();
        fs::rename(replacement, &path).unwrap();
        assert_eq!(
            apply(home.path(), &local, &reviewed.confirmation, || true).await,
            Err(StoreError::Conflict.into())
        );

        let reviewed = preview(home.path(), &local).await.unwrap();
        assert_eq!(
            apply(home.path(), &local, &reviewed.confirmation, || false).await,
            Err(StoreError::Unsafe.into())
        );
        assert_eq!(status(home.path()).await.unwrap().revision, 0);
        let saved = apply(home.path(), &local, &reviewed.confirmation, || true)
            .await
            .unwrap();
        assert_eq!(saved.fields, 5);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        let changed = original.replacen("{\n", "{\n  \"dbos\": {\"work_concurrency\": 4},\n", 1);
        fs::write(&path, &changed).unwrap();
        let pull = Intent::Pull {};
        let reviewed = preview(home.path(), &pull).await.unwrap();
        assert_eq!(reviewed.changes[0].field, WORK_CONCURRENCY);
        let saved = apply(home.path(), &pull, &reviewed.confirmation, || true)
            .await
            .unwrap();
        assert!(!saved.local_changed);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            changed.replace("\"work_concurrency\": 4", "\"work_concurrency\": 2")
        );
        fs::write(&path, &changed).unwrap();
        let pending = preview(home.path(), &pull).await.unwrap();
        Paths::defaults(home.path()).check_layout().unwrap();
        assert_eq!(
            preview(home.path(), &pull).await,
            Err(Error::EstablishedQueues)
        );
        assert_eq!(
            apply(home.path(), &pull, &pending.confirmation, || true).await,
            Err(Error::EstablishedQueues)
        );
        assert_eq!(fs::read_to_string(path).unwrap(), changed);
    }

    #[tokio::test]
    async fn unsafe_and_incompatible_config_never_creates_a_settings_copy() {
        let home = tempfile::tempdir().unwrap();
        core::init(home.path()).unwrap();
        let path = config_file(home.path());
        let original = fs::read_to_string(&path).unwrap();
        let marker = restore_marker(home.path());
        crate::safety::write_new(&marker, b"restore in progress").unwrap();
        assert_eq!(
            preview(home.path(), &Intent::Local {}).await,
            Err(StoreError::Unsafe.into())
        );
        fs::remove_file(marker).unwrap();
        for injected in [
            "\"dbos\":{\"model_concurrency\":1,\"server_concurrency\":2},",
            "\"models\":{},",
        ] {
            fs::write(&path, original.replacen('{', &format!("{{{injected}"), 1)).unwrap();
            assert_eq!(
                preview(home.path(), &Intent::Local {}).await,
                Err(StoreError::Incompatible.into())
            );
        }
        fs::write(&path, original).unwrap();
        assert_eq!(status(home.path()).await.unwrap().revision, 0);
    }
}
