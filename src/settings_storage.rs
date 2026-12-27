//! Reviewed storage of Forge capacity settings. The workflow database and its
//! runtime identity are resolved independently by the normal Forge startup.
use crate::{
    config_cli,
    config_file::ConfigFile,
    config_store::{Intent, Plan, Status, Store},
    core::{self, Policy},
    product_settings::{
        Change, Constraint, Field, FieldValue, Product, Snapshot, validate_changes,
    },
    settings::*,
};
pub use crate::{config_cli::StorageArgs, config_store::Error};
use serde_json::{Map, Value};
use std::path::Path;

const MAX_CONNECTIONS: &str = "database.max_connections";
const CONNECT_TIMEOUT: &str = "database.connect_timeout_seconds";
const WORK_CONCURRENCY: &str = "dbos.work_concurrency";
const MODEL_CONCURRENCY: &str = "dbos.model_concurrency";
const SERVER_CONCURRENCY: &str = "dbos.server_concurrency";

fn project(policy: &Policy) -> Result<Snapshot, Error> {
    let db = &policy.database;
    let dbos = &policy.dbos;
    let model = dbos.model_concurrency.unwrap_or(DEFAULT_MODEL_CONCURRENCY);
    let server = dbos
        .server_concurrency
        .unwrap_or(DEFAULT_SERVER_CONCURRENCY);
    if server > model {
        return Err(Error::Incompatible);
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
                .map_err(|_| Error::Incompatible)?,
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
    crate::product_settings::validate_snapshot(&snapshot).map_err(|_| Error::Incompatible)?;
    Ok(snapshot)
}

fn parse(bytes: &[u8]) -> Result<Map<String, Value>, Error> {
    crate::strict_json::parse_object(bytes)
        .map(|object| object.into_map())
        .map_err(|_| Error::Incompatible)
}

fn validate(home: &Path, doc: Map<String, Value>) -> Result<(Policy, Snapshot), Error> {
    let policy = serde_json::from_value(Value::Object(doc)).map_err(|_| Error::Incompatible)?;
    core::validate_policy(home, &policy).map_err(|_| Error::Incompatible)?;
    let snapshot = project(&policy)?;
    Ok((policy, snapshot))
}

fn candidate(
    home: &Path,
    source: &[u8],
    snapshot: &Snapshot,
    changes: &[Change],
) -> Result<Option<(String, Snapshot)>, Error> {
    if changes.is_empty() {
        return Ok(None);
    }
    validate_changes(snapshot, changes).map_err(|_| Error::Invalid)?;
    let mut expected = parse(source)?;
    let mut edited = std::str::from_utf8(source)
        .map_err(|_| Error::Incompatible)?
        .to_owned();
    for change in changes {
        let (section, key) = change.field.split_once('.').ok_or(Error::Invalid)?;
        let FieldValue::Integer(value) = change.value else {
            return Err(Error::Invalid);
        };
        let value = Value::from(value);
        expected
            .entry(section)
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or(Error::Incompatible)?
            .insert(key.to_owned(), value.clone());
        crate::product_json_fields::put_field(&mut edited, &[section, key], &value)
            .map_err(|_| Error::Incompatible)?;
    }
    if edited.len() as u64 > crate::safety::MAX_PRIVATE_BYTES
        || parse(edited.as_bytes())? != expected
    {
        return Err(Error::Incompatible);
    }
    let (_, applied) = validate(home, expected)?;
    Ok(Some((edited, applied)))
}

fn load(home: &Path, edit: bool) -> Result<(ConfigFile<'_>, Store, Snapshot), Error> {
    let source = ConfigFile::open(home, edit).map_err(|error| {
        if error.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::WOULDBLOCK) {
            Error::Conflict
        } else {
            Error::Unsafe
        }
    })?;
    let (policy, snapshot) = validate(home, parse(&source.bytes)?)?;
    let store = Store::new(home, Product::Forge, &core::hash(policy.home_id))?;
    Ok((source, store, snapshot))
}

pub(crate) async fn status(home: &Path) -> Result<Status, Error> {
    let (_, store, snapshot) = load(home, false)?;
    store.status(&snapshot).await
}

pub(crate) async fn preview(home: &Path, intent: &Intent) -> Result<Plan, Error> {
    let (source, store, snapshot) = load(home, false)?;
    let mut plan = store.preview(&snapshot, intent).await?;
    candidate(home, &source.bytes, &snapshot, &plan.changes)?;
    source.verify().map_err(|_| Error::Conflict)?;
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
        return Err(Error::Conflict);
    }
    let candidate = candidate(home, &source.bytes, &snapshot, &plan.changes)?;
    let staged = candidate
        .as_ref()
        .map(|(bytes, _)| source.stage(bytes.as_bytes()))
        .transpose()
        .map_err(|_| Error::Unavailable)?;
    source.verify().map_err(|_| Error::Conflict)?;
    if !authorized() {
        return Err(Error::Unsafe);
    }
    store.commit(&snapshot, intent, &plan.confirmation).await?;
    if let Some(staged) = staged {
        staged.publish().map_err(|_| Error::Unconfirmed)?;
    } else {
        source.verify().map_err(|_| Error::Unconfirmed)?;
    }
    let effective = candidate.as_ref().map_or(&snapshot, |(_, applied)| applied);
    store
        .status(effective)
        .await
        .map_err(|_| Error::Unconfirmed)
}

pub async fn cli(home: &Path, args: StorageArgs) -> anyhow::Result<()> {
    match (args.request()?, args.confirmation) {
        (Some(intent), Some(review)) => {
            let result = apply(home, &intent, &review, || true).await?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{}", config_cli::status_text(&result));
                println!("Restart Forge to activate any values staged in config.json.");
            }
        }
        (Some(intent), None) => {
            let plan = preview(home, &intent).await?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            } else {
                println!("{}", config_cli::review_text(&plan));
            }
        }
        (None, _) => {
            let result = status(home).await?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{}", config_cli::status_text(&result));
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
            Err(Error::Conflict)
        );

        let reviewed = preview(home.path(), &local).await.unwrap();
        assert_eq!(
            apply(home.path(), &local, &reviewed.confirmation, || false).await,
            Err(Error::Unsafe)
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
            Err(Error::Unsafe)
        );
        fs::remove_file(marker).unwrap();
        for injected in [
            "\"dbos\":{\"model_concurrency\":1,\"server_concurrency\":2},",
            "\"models\":{},",
        ] {
            fs::write(&path, original.replacen('{', &format!("{{{injected}"), 1)).unwrap();
            assert_eq!(
                preview(home.path(), &Intent::Local {}).await,
                Err(Error::Incompatible)
            );
        }
        fs::write(&path, original).unwrap();
        assert_eq!(status(home.path()).await.unwrap().revision, 0);
    }
}
