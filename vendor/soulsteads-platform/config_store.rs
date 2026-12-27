//! Bounded, versioned product settings. Never serialize deployment grants,
//! executable paths, credentials or infrastructure from a product document.
#![forbid(unsafe_code)]
use std::fmt;

pub const MAX_DOCUMENT: usize = 256 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct Record {
    pub revision: i64,
    pub document: String,
}

impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Record")
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Unsafe,
    Incompatible,
    Unavailable,
    Conflict,
    Unconfirmed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "Check the settings and connection details.",
            Self::Unsafe => "Check storage ownership, access grants and server identity.",
            Self::Incompatible => {
                "This store or its saved settings are incompatible with this installation."
            }
            Self::Unavailable => {
                "Settings storage is unavailable. Check the connection and try again."
            }
            Self::Conflict => "Settings changed since the review. Refresh and review them again.",
            Self::Unconfirmed => {
                "The save could not be confirmed. Reload both copies before retrying."
            }
        })
    }
}

impl std::error::Error for Error {}

/// The same scope may be used by multiple machines in one deployment.
pub fn valid_scope(scope: &str) -> bool {
    (1..=64).contains(&scope.len())
        && scope.as_bytes()[0].is_ascii_alphanumeric()
        && scope
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

#[cfg(unix)]
pub use settings::*;

#[cfg(unix)]
mod settings {
    use super::*;
    use crate::{
        config_postgres::{self as postgres, PostgresProfile},
        config_sqlite::Local,
        product_settings::{
            validate_changes, validate_snapshot, Change, FieldValue, Product, Snapshot,
        },
        strict_json,
    };
    use serde::{de::DeserializeOwned, Deserialize, Serialize};
    use sha2::{Digest, Sha256};
    use std::{collections::BTreeMap, path::Path};
    use uuid::Uuid;

    const VERSION: u8 = 1;
    type Values = BTreeMap<String, FieldValue>;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Backend {
        Sqlite,
        Postgresql,
    }

    /// A connection is accepted only for explicit enrollment. Never return
    /// the intent, the password, or the credential filename to a browser.
    #[derive(Clone, Deserialize)]
    #[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
    pub enum Intent {
        Local {},
        Connect {
            scope: String,
            profile: PostgresProfile,
        },
        Sync {},
        Pull {},
        Publish {},
    }

    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    pub struct Status {
        pub product: Product,
        pub backend: Backend,
        pub scope: String,
        pub revision: i64,
        pub shared_revision: Option<i64>,
        pub local_changed: bool,
        /// The product now exposes different fields. Require a fresh local
        /// baseline before reading credentials or contacting a database.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub reset_required: bool,
        pub host: Option<String>,
        pub port: Option<u16>,
        pub database: Option<String>,
        pub fields: usize,
    }

    /// 'changes' must go through the product's existing preview, admission
    /// and persistence boundary. 'stored_changes' only describes a DB write.
    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    pub struct Plan {
        pub backend: Backend,
        pub scope: String,
        pub action: String,
        pub revision: i64,
        pub shared_revision: Option<i64>,
        pub changes: Vec<Change>,
        pub stored_changes: Vec<Change>,
        pub confirmation: String,
    }

    #[derive(Clone)]
    pub struct Store {
        local: Local,
        product: Product,
        instance: String,
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Document {
        version: u8,
        product: Product,
        scope: String,
        values: Values,
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Binding {
        version: u8,
        product: Product,
        instance: String,
        values: Values,
        shared: Option<Shared>,
    }

    #[derive(Clone, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Shared {
        scope: String,
        revision: i64,
        profile: Uuid,
        host: String,
        port: u16,
        database: String,
        trust: String,
    }

    struct Prepared {
        plan: Plan,
        target: Values,
        previous: Option<Binding>,
        profile: Option<PostgresProfile>,
    }

    fn encode<T: Serialize>(object: &T) -> Result<String, Error> {
        let bytes = serde_json::to_string(object).map_err(|_| Error::Invalid)?;
        if bytes.len() > MAX_DOCUMENT {
            return Err(Error::Invalid);
        }
        Ok(bytes)
    }
    fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
        if bytes.len() > MAX_DOCUMENT {
            return Err(Error::Incompatible);
        }
        let object = strict_json::parse_object(bytes).map_err(|_| Error::Incompatible)?;
        serde_json::from_value(serde_json::Value::Object(object.into_map()))
            .map_err(|_| Error::Incompatible)
    }
    fn trust(profile: &PostgresProfile) -> String {
        format!(
            "{:x}",
            Sha256::digest(profile.ca_pem.as_deref().unwrap_or("public-roots"))
        )
    }
    fn values(snapshot: &Snapshot) -> Result<Values, Error> {
        validate_snapshot(snapshot).map_err(|_| Error::Invalid)?;
        if snapshot.fields.is_empty() {
            return Err(Error::Invalid);
        }
        Ok(snapshot
            .fields
            .iter()
            .map(|f| (f.id.clone(), f.value.clone()))
            .collect())
    }
    fn diff(from: Option<&Values>, to: &Values) -> Vec<Change> {
        to.iter()
            .filter(|(k, v)| from.and_then(|f| f.get(*k)) != Some(*v))
            .map(|(field, value)| Change {
                field: field.clone(),
                value: value.clone(),
            })
            .collect()
    }
    fn check_values(snapshot: &Snapshot, saved: &Values) -> Result<(), Error> {
        if saved.len() != snapshot.fields.len() {
            return Err(Error::Incompatible);
        }
        for part in diff(None, saved).chunks(64) {
            validate_changes(snapshot, part).map_err(|_| Error::Incompatible)?;
        }
        Ok(())
    }

    // A changed set of field IDs can be expected after editing an agent list.
    // Validate every retained value as usual. Removed values must never be
    // projected back to the caller or used to populate another copy.
    fn reset_required(snapshot: &Snapshot, previous: Option<&Binding>) -> Result<bool, Error> {
        let Some(binding) = previous else {
            return Ok(false);
        };
        let saved = &binding.values;
        let retained = snapshot
            .fields
            .iter()
            .filter_map(|field| {
                saved.get(&field.id).map(|value| Change {
                    field: field.id.clone(),
                    value: value.clone(),
                })
            })
            .collect::<Vec<_>>();
        for part in retained.chunks(64) {
            validate_changes(snapshot, part).map_err(|_| Error::Incompatible)?;
        }
        Ok(retained.len() != saved.len() || retained.len() != snapshot.fields.len())
    }

    // Both sides are compared to this installation's last confirmed copy.
    // Equal edits converge. Conflicting edits require a deliberate direction.
    fn merge(base: &Values, current: &Values, stored: &Values) -> Result<Values, Error> {
        let mut target = stored.clone();
        for (key, value) in current {
            if base.get(key) != Some(value) {
                if stored.get(key) != base.get(key) && stored.get(key) != Some(value) {
                    return Err(Error::Conflict);
                }
                target.insert(key.clone(), value.clone());
            }
        }
        Ok(target)
    }

    impl Store {
        pub fn new(root: &Path, product: Product, instance: &str) -> Result<Self, Error> {
            if !valid_scope(instance) {
                return Err(Error::Invalid);
            }
            Ok(Self {
                local: Local::new(root, product)?,
                product,
                instance: instance.to_owned(),
            })
        }

        fn binding(&self) -> Result<(i64, Option<Binding>), Error> {
            let Some(record) = self.local.read(&self.instance)? else {
                return Ok((0, None));
            };
            let binding: Binding = decode(record.document.as_bytes())?;
            if binding.version != VERSION
                || binding.product != self.product
                || binding.instance != self.instance
                || !(1..=256).contains(&binding.values.len())
                || binding.shared.as_ref().is_some_and(|s| {
                    !valid_scope(&s.scope)
                        || s.revision < 1
                        || !postgres::valid_destination(&s.host, s.port, &s.database)
                        || s.trust.len() != 64
                        || !s.trust.bytes().all(|b| b.is_ascii_hexdigit())
                })
            {
                return Err(Error::Incompatible);
            }
            Ok((record.revision, Some(binding)))
        }

        /// Does not contact PostgreSQL, even while offline.
        pub async fn status(&self, snapshot: &Snapshot) -> Result<Status, Error> {
            let current = values(snapshot)?;
            let (revision, binding) = self.binding()?;
            let shared = binding.as_ref().and_then(|b| b.shared.as_ref());
            Ok(Status {
                product: self.product,
                backend: if shared.is_some() {
                    Backend::Postgresql
                } else {
                    Backend::Sqlite
                },
                scope: shared
                    .map(|s| s.scope.clone())
                    .unwrap_or_else(|| "default".to_owned()),
                revision,
                shared_revision: shared.map(|s| s.revision),
                local_changed: binding.as_ref().is_some_and(|b| b.values != current),
                reset_required: reset_required(snapshot, binding.as_ref())?,
                host: shared.map(|s| s.host.clone()),
                port: shared.map(|s| s.port),
                database: shared.map(|s| s.database.clone()),
                fields: current.len(),
            })
        }

        fn profile(&self, shared: &Shared) -> Result<PostgresProfile, Error> {
            let bytes = self.local.load_profile(shared.profile)?;
            let profile: PostgresProfile = decode(&bytes)?;
            profile.validate()?;
            if profile.host != shared.host
                || profile.port != shared.port
                || profile.database != shared.database
                || trust(&profile) != shared.trust
            {
                return Err(Error::Unsafe);
            }
            Ok(profile)
        }

        /// Preview uses only SELECT and local reads. The product authenticates
        /// the owner and holds the raw intent privately for a bounded review.
        pub async fn preview(&self, snapshot: &Snapshot, intent: &Intent) -> Result<Plan, Error> {
            Ok(self.prepare(snapshot, intent).await?.plan)
        }

        async fn prepare(&self, snapshot: &Snapshot, intent: &Intent) -> Result<Prepared, Error> {
            let current = values(snapshot)?;
            let (revision, previous) = self.binding()?;
            let reset = reset_required(snapshot, previous.as_ref())?;
            if reset && !matches!(intent, Intent::Local {}) {
                return Err(Error::Incompatible);
            }
            let shared = previous.as_ref().and_then(|p| p.shared.as_ref());
            let (scope, profile) = match intent {
                Intent::Local {} => ("default".into(), None),
                Intent::Connect { scope, profile } => {
                    if !valid_scope(scope) {
                        return Err(Error::Invalid);
                    }
                    profile.validate()?;
                    (scope.clone(), Some(profile.clone()))
                }
                _ => match shared {
                    Some(s) => (s.scope.clone(), Some(self.profile(s)?)),
                    None if previous.is_some() => ("default".into(), None),
                    None => return Err(Error::Invalid),
                },
            };
            let mut shared_revision = None;
            let stored = if let Some(profile) = &profile {
                match postgres::read(profile, self.product, &scope).await? {
                    Some(record) => {
                        let doc: Document = decode(record.document.as_bytes())?;
                        if doc.product != self.product
                            || doc.version != VERSION
                            || doc.scope != scope
                        {
                            return Err(Error::Incompatible);
                        }
                        check_values(snapshot, &doc.values)?;
                        if !matches!(intent, Intent::Connect { .. })
                            && shared.is_some_and(|link| {
                                record.revision < link.revision
                                    || (record.revision == link.revision
                                        && previous
                                            .as_ref()
                                            .is_some_and(|p| p.values != doc.values))
                            })
                        {
                            return Err(Error::Incompatible);
                        }
                        shared_revision = Some(record.revision);
                        Some(doc.values)
                    }
                    None if matches!(intent, Intent::Connect { .. }) => None,
                    None => return Err(Error::Incompatible),
                }
            } else if reset {
                None
            } else {
                previous.as_ref().map(|p| p.values.clone())
            };
            let (action, target) = match intent {
                Intent::Local {} if reset => ("reset", current.clone()),
                Intent::Local {} => ("local", current.clone()),
                Intent::Connect { .. } => match &stored {
                    Some(saved) => ("join", saved.clone()),
                    None => ("create", current.clone()),
                },
                Intent::Pull {} => ("pull", stored.clone().ok_or(Error::Invalid)?),
                Intent::Publish {} => ("publish", current.clone()),
                Intent::Sync {} => (
                    "sync",
                    merge(
                        &previous.as_ref().ok_or(Error::Invalid)?.values,
                        &current,
                        stored.as_ref().ok_or(Error::Invalid)?,
                    )?,
                ),
            };
            let changes = diff(Some(&current), &target);
            if changes.len() > 64 {
                return Err(Error::Incompatible);
            }
            let stored_changes = diff(stored.as_ref(), &target);
            let mut plan = Plan {
                backend: if profile.is_some() {
                    Backend::Postgresql
                } else {
                    Backend::Sqlite
                },
                scope,
                action: action.into(),
                revision,
                shared_revision,
                changes,
                stored_changes,
                confirmation: String::new(),
            };
            // Bind the host, typed values and destination, including the public
            // trust roots. Do not hash secrets into the operator's receipt.
            let address = profile
                .as_ref()
                .map(|p| (&p.host, p.port, &p.database, trust(p)));
            let receipt = serde_json::to_vec(&(
                "settings-review-v1",
                self.product,
                &self.instance,
                self.local.root_id(),
                snapshot,
                &previous,
                &stored,
                address,
                &plan,
            ))
            .map_err(|_| Error::Invalid)?;
            plan.confirmation = format!("{:x}", Sha256::digest(receipt));
            Ok(Prepared {
                plan,
                target,
                previous,
                profile,
            })
        }

        /// Recheck the authoritative projection, previous binding and database
        /// revision before writing. The caller must apply any returned changes
        /// via the same product review, reloading on an uncertain outcome.
        pub async fn commit(
            &self,
            snapshot: &Snapshot,
            intent: &Intent,
            confirmation: &str,
        ) -> Result<Plan, Error> {
            let _guard = self.local.lock()?;
            let Prepared {
                plan,
                target,
                previous,
                profile,
            } = self.prepare(snapshot, intent).await?;
            if plan.confirmation != confirmation {
                return Err(Error::Conflict);
            }
            let old = previous
                .as_ref()
                .and_then(|b| b.shared.as_ref())
                .map(|s| s.profile);
            let enrolling = matches!(intent, Intent::Connect { .. });
            let new_id = if enrolling {
                Some(Uuid::new_v4())
            } else if profile.is_some() {
                old
            } else {
                None
            };
            let write_remote = profile.is_some() && !plan.stored_changes.is_empty();
            let shared = if let Some(p) = &profile {
                let revision = if write_remote {
                    plan.shared_revision
                        .unwrap_or(0)
                        .checked_add(1)
                        .ok_or(Error::Incompatible)?
                } else {
                    plan.shared_revision.ok_or(Error::Incompatible)?
                };
                Some(Shared {
                    scope: plan.scope.clone(),
                    revision,
                    profile: new_id.ok_or(Error::Invalid)?,
                    host: p.host.clone(),
                    port: p.port,
                    database: p.database.clone(),
                    trust: trust(p),
                })
            } else {
                None
            };
            let binding = Binding {
                version: VERSION,
                product: self.product,
                instance: self.instance.clone(),
                values: target,
                shared,
            };
            let local_text = encode(&binding)?;
            if let Some(profile) = &profile {
                let document = encode(&Document {
                    version: VERSION,
                    product: self.product,
                    scope: plan.scope.clone(),
                    values: binding.values.clone(),
                })?;
                if enrolling {
                    self.local
                        .save_profile(new_id.ok_or(Error::Invalid)?, encode(profile)?.as_bytes())?;
                }
                let result = if write_remote {
                    postgres::write(
                        profile,
                        self.product,
                        &plan.scope,
                        plan.shared_revision,
                        &document,
                    )
                    .await
                    .map(|_| ())
                } else {
                    Ok(())
                };
                if let Err(err) = result {
                    if enrolling {
                        let _ = self.local.forget_profile(new_id.ok_or(Error::Invalid)?);
                    }
                    return Err(err);
                }
            }
            let expected = (plan.revision > 0).then_some(plan.revision);
            if let Err(error) = self.local.write(&self.instance, expected, &local_text) {
                if enrolling && error != Error::Unconfirmed {
                    let _ = self.local.forget_profile(new_id.ok_or(Error::Invalid)?);
                }
                return Err(if write_remote {
                    Error::Unconfirmed
                } else {
                    error
                });
            }
            if let Some(id) = old.filter(|old| Some(*old) != new_id) {
                self.local
                    .forget_profile(id)
                    .map_err(|_| Error::Unconfirmed)?;
            }
            Ok(plan)
        }
    }
}
