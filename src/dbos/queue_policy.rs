//! An explicit, stopped-home change to one existing native queue registration.
use super::{Error, RuntimeConfig, identity_document, queue_policies, verify_identity_document};
use crate::{config_file::ConfigFile, core, settings};
use ::dbos::sysdb::{
    INTERNAL_QUEUE, SystemDatabase, postgres,
    types::{AppScope, Change, QueueRecord, QueueUpdate, WorkflowFilter, WorkflowStatus},
};
use anyhow::Result;
use clap::{Args as ClapArgs, ValueEnum};
use serde::Serialize;
use std::{path::Path, time::Duration};

#[derive(ClapArgs)]
pub struct Args {
    /// The existing queue to review.
    queue: Selection,
    /// Apply the exact reviewed change while the home is still stopped and drained.
    #[arg(long, value_name = "REVIEW")]
    confirm: Option<String>,
    /// Show machine-readable limits and confirmation.
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Selection {
    Work,
    Models,
}

impl Selection {
    fn index(self) -> usize {
        match self {
            Self::Work => 0,
            Self::Models => 1,
        }
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct Capacity {
    concurrency: i32,
    partition_concurrency: Option<i32>,
}

impl Capacity {
    fn from_row(row: &QueueRecord) -> Result<Self> {
        let concurrency = row
            .concurrency
            .filter(|value| *value > 0)
            .ok_or(Error::Config(
                "the native queue has no supported positive capacity",
            ))?;
        if row
            .partition_concurrency
            .is_some_and(|value| !(1..=concurrency).contains(&value))
        {
            return Err(
                Error::Config("the native queue has unsupported partition capacity").into(),
            );
        }
        Ok(Self {
            concurrency,
            partition_concurrency: row.partition_concurrency,
        })
    }
}

#[derive(Debug, Serialize)]
struct Review {
    queue: String,
    current: Capacity,
    requested: Capacity,
    confirmation: Option<String>,
    applied: bool,
    other_queue_pending: bool,
}

const DRAIN_NOTICE: &str = "Forge has unfinished workflow admissions or native work. Restore the registered limits if needed, start Forge to let the work settle, then stop it and review again.";
const STORAGE_NOTICE: &str = "The native queue update could not be confirmed. Leave Forge stopped and run queue-policy again to inspect the stored limits.";

fn requested_rows(config: &RuntimeConfig) -> [QueueRecord; 2] {
    queue_policies(config).map(|(name, options)| QueueRecord {
        name,
        application_name: Some(config.application.clone()),
        concurrency: options.concurrency,
        worker_concurrency: options.worker_concurrency,
        rate_limit: options.rate_limit,
        partition_concurrency: options.partition_concurrency,
        partition_worker_concurrency: options.partition_worker_concurrency,
        partition_rate_limit: options.partition_rate_limit,
        polling_interval: options.polling_interval,
    })
}

async fn read_queues(
    database: &postgres::PostgresSystemDatabase,
    requested: &[QueueRecord; 2],
) -> Result<[QueueRecord; 2]> {
    let mut rows = database.list_queues(&AppScope::Any).await.map_err(|_| {
        Error::Config(
            "Cannot read the native queue registrations. Check Forge's workflow database.",
        )
    })?;
    rows.retain(|row| row.name != INTERNAL_QUEUE);
    if rows.len() != 2 {
        return Err(Error::Config(
            "expected the two existing Forge queues in the sealed DBOS schema",
        )
        .into());
    }
    let mut result = requested.clone();
    for (index, desired) in requested.iter().enumerate() {
        let found = rows
            .iter()
            .position(|row| row.name == desired.name)
            .ok_or(Error::Config("a required native Forge queue is missing"))?;
        let row = rows.remove(found);
        Capacity::from_row(&row)?;
        let expected_shape = QueueRecord {
            concurrency: row.concurrency,
            partition_concurrency: row.partition_concurrency,
            ..desired.clone()
        };
        if row != expected_shape || row.is_partitioned() != desired.is_partitioned() {
            return Err(Error::Config(
                "the stored queue has a different owner or unsupported queue options",
            )
            .into());
        }
        result[index] = row;
    }
    Ok(result)
}

async fn ensure_drained(
    database: &postgres::PostgresSystemDatabase,
    admission: &super::admission::AdmissionStore,
    registered: &[QueueRecord; 2],
) -> Result<()> {
    if admission.remaining()? == 0 {
        let active = database
            .list_workflows(
                &WorkflowFilter {
                    app_scope: AppScope::Any,
                    status: vec![
                        WorkflowStatus::Pending,
                        WorkflowStatus::Enqueued,
                        WorkflowStatus::Delayed,
                    ],
                    limit: Some(1),
                    load_input: false,
                    load_output: false,
                    ..Default::default()
                },
                None,
            )
            .await
            .map_err(|_| Error::Config("Cannot verify that native DBOS workflows have drained."))?;
        if active.is_empty() {
            return Ok(());
        }
    }
    let work = Capacity::from_row(&registered[0])?;
    let models = Capacity::from_row(&registered[1])?;
    let server = models.partition_concurrency.ok_or(Error::Config(
        "the native models queue lacks a partition capacity",
    ))?;
    settings::refuse(format!(
        "{DRAIN_NOTICE} Registered values are dbos.work_concurrency={}, dbos.model_concurrency={}, and dbos.server_concurrency={server}.",
        work.concurrency, models.concurrency,
    ))
}

async fn review(
    database: &postgres::PostgresSystemDatabase,
    config: &RuntimeConfig,
    source: &ConfigFile<'_>,
    admission: &super::admission::AdmissionStore,
    args: &Args,
) -> Result<Review> {
    let desired = requested_rows(config);
    let existing = read_queues(database, &desired).await?;
    ensure_drained(database, admission, &existing).await?;
    let index = args.queue.index();
    let current = &existing[index];
    let requested = &desired[index];
    let mut result = Review {
        queue: requested.name.clone(),
        current: Capacity::from_row(current)?,
        requested: Capacity::from_row(requested)?,
        confirmation: None,
        applied: false,
        other_queue_pending: existing[1 - index] != desired[1 - index],
    };
    if current == requested {
        return Ok(result);
    }

    let receipt = core::hash(serde_json::to_vec(&(
        "soulsteads-forge-native-queue-review-v1",
        &config.home_id,
        &config.schema,
        &config.application,
        &config.app_version,
        config.database_binding(),
        &result,
    ))?);
    let confirmation = source.confirmation(&receipt);
    source.verify().map_err(|_| {
        Error::Config("Forge config changed during review. Inspect the queue again.")
    })?;
    let Some(provided) = &args.confirm else {
        result.confirmation = Some(confirmation);
        return Ok(result);
    };
    if *provided != confirmation {
        return Err(Error::Config(
            "The stored queue or saved configuration changed. Review the queue again.",
        )
        .into());
    }

    let change = QueueUpdate {
        concurrency: Change::Set(requested.concurrency),
        partition_concurrency: if requested.partition_concurrency.is_some() {
            Change::Set(requested.partition_concurrency)
        } else {
            Change::default()
        },
        ..Default::default()
    };
    let validate = |before: &QueueRecord, after: &QueueRecord| {
        if before != current || after != requested {
            return Err(::dbos::sysdb::Error::InvalidInput {
                field: "queue_policy".into(),
                detail: "the reviewed queue changed before its update".into(),
            });
        }
        Ok(())
    };
    let update = tokio::time::timeout(
        Duration::from_secs(config.connect_timeout_seconds),
        database.update_queue(&requested.name, &change, &validate),
    )
    .await
    .map_err(|_| Error::Config(STORAGE_NOTICE))?;
    let updated = update.map_err(|error| match error {
        ::dbos::sysdb::Error::InvalidInput { .. } | ::dbos::sysdb::Error::NotRegistered { .. } => {
            Error::Config("The stored queue changed. Review the queue again.")
        }
        _ => Error::Config(STORAGE_NOTICE),
    })?;
    if updated.after != *requested {
        return Err(Error::Config(STORAGE_NOTICE).into());
    }
    source.verify().map_err(|_| Error::Config(STORAGE_NOTICE))?;
    result.applied = true;
    Ok(result)
}

pub async fn run(
    home: &Path,
    overrides: &settings::Overrides,
    env: settings::Env<'_>,
    args: Args,
) -> Result<()> {
    let source = ConfigFile::open(home, true).map_err(|_| Error::Home(
        "Config is unavailable for review. Check private home ownership and finish any active configuration edit or recovery.",
    ))?;
    let policy: core::Policy =
        serde_json::from_slice(&source.bytes).map_err(settings::config_parse_error)?;
    core::validate_policy(home, &policy)?;
    let resolved = settings::Settings::resolve(home.to_path_buf(), &policy, overrides, env)?;
    let config = resolved.runtime_config(&policy)?;
    let paths = &resolved.paths;
    let _owner = crate::safety::HomeLock::acquire_existing(paths).map_err(|_| Error::Home(
        "Review requires an initialized Forge home with its executor stopped and its owner lock available.",
    ))?;
    paths.verify_existing_layout()?;
    verify_identity_document(&paths.dbos_identity, &identity_document(home, &config)?)?;
    let admission = super::admission::AdmissionStore::read_only(paths, &config.home_id)?;
    let database_options = postgres::Config {
        migrate: false,
        use_listen_notify: false,
        max_connections: 2,
        settings: postgres::Settings {
            schema: &config.schema,
            application_name: Some(&config.application),
            ..Default::default()
        },
        ..postgres::Config::new(&config.database_url)
    };
    let database = tokio::time::timeout(
        Duration::from_secs(config.connect_timeout_seconds),
        postgres::PostgresSystemDatabase::connect(&database_options),
    )
    .await
    .map_err(|_| Error::Config("Timed out connecting to the established workflow database."))?
    .map_err(|_| {
        Error::Config("Cannot verify the established DBOS schema. Check Forge's workflow database.")
    })?;
    let result = review(&database, &config, &source, &admission, &args).await;
    database.close().await;
    let result = result?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        println!("{}", result.queue);
        println!(
            "  Registered capacity {}",
            serde_json::to_string(&result.current)?
        );
        println!(
            "  Saved capacity      {}",
            serde_json::to_string(&result.requested)?
        );
        if let Some(confirmation) = &result.confirmation {
            println!("Review only. Repeat with --confirm {confirmation}");
        } else if result.applied {
            println!("The reviewed queue capacity is registered.");
        } else {
            println!("The stored queue already matches the saved capacity.");
        }
        if result.other_queue_pending {
            println!("Review the other queue's saved capacity before starting Forge.");
        }
    }
    Ok(())
}
