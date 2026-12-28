//! Runtime-selectable database API for bounded versioned JSON documents.
//! A driver is bound to one admitted product namespace. Only the driver
//! knows SQL, authentication, transaction and file formats. Applications
//! using settings should use Store for field admission and review.
#![forbid(unsafe_code)]
use std::{fmt, future::Future, pin::Pin};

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

/// A boxed future keeps the contract object safe without an async macro
/// or a dependency on a particular network or database runtime.
pub type Operation<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// Implement this at the driver boundary. Neither operation may switch
/// products or scopes. Reads must never initialize a database. A write
/// compares the exact revision and updates atomically within one database.
/// A missing expected revision means create-only. Return Conflict for a
/// mismatched revision, Unconfirmed for a possibly committed write. Never
/// replay an operation whose outcome is unknown.
pub trait Driver: Send + Sync {
    fn read<'a>(&'a self, scope: &'a str) -> Operation<'a, Option<Record>>;
    fn compare_and_set<'a>(
        &'a self,
        scope: &'a str,
        expected: Option<i64>,
        document: &'a str,
    ) -> Operation<'a, Record>;
}

/// A product can choose a database at runtime and use the same operations
/// for every driver. Validation on both sides of the driver is shared.
pub struct Database<'a> {
    driver: Box<dyn Driver + 'a>,
}

fn valid_document(document: &str) -> bool {
    document.len() <= MAX_DOCUMENT && crate::strict_json::parse_object(document.as_bytes()).is_ok()
}

impl<'a> Database<'a> {
    pub fn new(driver: impl Driver + 'a) -> Self {
        Self {
            driver: Box::new(driver),
        }
    }

    pub async fn read(&self, scope: &str) -> Result<Option<Record>, Error> {
        if !valid_scope(scope) {
            return Err(Error::Invalid);
        }
        let row = self.driver.read(scope).await?;
        if row
            .as_ref()
            .is_some_and(|r| r.revision <= 0 || !valid_document(&r.document))
        {
            return Err(Error::Incompatible);
        }
        Ok(row)
    }

    pub async fn compare_and_set(
        &self,
        scope: &str,
        expected: Option<i64>,
        document: &str,
    ) -> Result<Record, Error> {
        if !valid_scope(scope)
            || !valid_document(document)
            || expected.is_some_and(|revision| revision <= 0 || revision == i64::MAX)
        {
            return Err(Error::Invalid);
        }
        let row = self
            .driver
            .compare_and_set(scope, expected, document)
            .await?;
        if row.revision != expected.unwrap_or_default() + 1 || row.document != document {
            return Err(Error::Unconfirmed);
        }
        Ok(row)
    }
}
