//! Bounded one-use reviews for settings workflows that hold a private intent
//! between preview and confirmation. Authorize the caller before every call.
//! Never use a browser-provided owner identifier or store a credential in a ticket.
#![forbid(unsafe_code)]
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{runtime::Handle, sync::oneshot, time::Instant};
use uuid::Uuid;

const CAPACITY: usize = 16;
pub const LIFETIME: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewError {
    Busy,
    Expired,
    Unavailable,
}
impl fmt::Display for ReviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Busy => "Too many pending reviews. Cancel a review or try again in two minutes.",
            Self::Expired => "This review is no longer available. Review the settings again.",
            Self::Unavailable => "Settings review is temporarily unavailable.",
        })
    }
}
impl std::error::Error for ReviewError {}

struct Entry<K, V> {
    owner: K,
    value: V,
    until: Instant,
    // Dropping the sender on consumption stops the cleanup task early.
    _cancel: oneshot::Sender<()>,
}
type Table<K, V> = Mutex<HashMap<Uuid, Entry<K, V>>>;

/// Each product supplies an opaque authenticated session binding K and the
/// private reviewed record V. Only a random ticket crosses the browser boundary.
/// Issuing a review requires a running Tokio runtime with time enabled.
pub struct Reviews<K, V> {
    table: Arc<Table<K, V>>,
}

impl<K, V> Default for Reviews<K, V> {
    fn default() -> Self {
        Self {
            table: Arc::default(),
        }
    }
}

impl<K: Eq + Send + 'static, V: Send + 'static> Reviews<K, V> {
    pub fn issue(&self, owner: K, value: V) -> Result<Uuid, ReviewError> {
        self.issue_for(owner, value, LIFETIME)
    }

    fn issue_for(&self, owner: K, value: V, lifetime: Duration) -> Result<Uuid, ReviewError> {
        let runtime = Handle::try_current().map_err(|_| ReviewError::Unavailable)?;
        let mut table = self.table.lock().map_err(|_| ReviewError::Unavailable)?;
        let now = Instant::now();
        table.retain(|_, entry| entry.until > now);
        if table.len() >= CAPACITY {
            return Err(ReviewError::Busy);
        }
        let id = Uuid::new_v4();
        let until = now + lifetime;
        let (cancel, cancelled) = oneshot::channel();
        table.insert(
            id,
            Entry {
                owner,
                value,
                until,
                _cancel: cancel,
            },
        );
        let weak = Arc::downgrade(&self.table);
        runtime.spawn(async move {
            tokio::select! {
                _ = cancelled => (),
                _ = tokio::time::sleep_until(until) => {
                    if let Some(table) = weak.upgrade() {
                        let _ = table.lock().map(|mut entries| entries.remove(&id));
                    }
                }
            }
        });
        Ok(id)
    }

    /// Consume before any write. The same operation can discard a cancelled
    /// review. A mismatched session cannot see or invalidate another review.
    pub fn take(&self, owner: &K, ticket: Uuid) -> Result<V, ReviewError> {
        self.take_if(owner, ticket, |_| true)
    }

    /// A console can serve several machines, products or vaults in one
    /// session. A request for the wrong target must not consume a ticket.
    /// Only compare the retained binding here. The check runs under a lock.
    pub fn take_if(
        &self,
        owner: &K,
        ticket: Uuid,
        matches_target: impl FnOnce(&V) -> bool,
    ) -> Result<V, ReviewError> {
        let mut table = self.table.lock().map_err(|_| ReviewError::Unavailable)?;
        let entry = table.get(&ticket).ok_or(ReviewError::Expired)?;
        if &entry.owner != owner {
            return Err(ReviewError::Expired);
        }
        if entry.until <= Instant::now() {
            table.remove(&ticket);
            return Err(ReviewError::Expired);
        }
        if !matches_target(&entry.value) {
            return Err(ReviewError::Expired);
        }
        Ok(table.remove(&ticket).ok_or(ReviewError::Expired)?.value)
    }

    pub fn revoke(&self, owner: &K) -> Result<(), ReviewError> {
        let mut table = self.table.lock().map_err(|_| ReviewError::Unavailable)?;
        table.retain(|_, entry| &entry.owner != owner);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn sessions_are_isolated_and_every_confirmation_is_consumed_once() {
        let queue = Reviews::default();
        let first = queue.issue("a", 42).unwrap();
        let second = queue.issue("b", 43).unwrap();
        assert_eq!(queue.take(&"b", first), Err(ReviewError::Expired));
        assert_eq!(queue.take(&"a", first), Ok(42));
        assert_eq!(queue.take(&"a", first), Err(ReviewError::Expired));
        for _ in 1..CAPACITY {
            queue.issue("a", 0).unwrap();
        }
        assert_eq!(queue.issue("c", 1), Err(ReviewError::Busy));
        queue.revoke(&"a").unwrap();
        assert_eq!(queue.take(&"b", second), Ok(43));
        assert!(queue.table.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn wrong_target_preserves_the_ticket_and_logout_revokes_all_targets() {
        let queue = Reviews::default();
        let ticket = queue.issue("session", ("north", "messaging")).unwrap();
        let other = queue.issue("session", ("south", "manager")).unwrap();
        assert_eq!(
            queue.take_if(&"stranger", ticket, |_| panic!("foreign review")),
            Err(ReviewError::Expired)
        );
        assert_eq!(
            queue.take_if(&"session", ticket, |p| p.0 == "south"),
            Err(ReviewError::Expired)
        );
        assert_eq!(
            queue.take_if(&"session", ticket, |p| p.0 == "north"),
            Ok(("north", "messaging"))
        );
        let last = queue.issue("session", ("west", "router")).unwrap();
        queue.revoke(&"session").unwrap();
        for id in [ticket, other, last] {
            assert_eq!(queue.take(&"session", id), Err(ReviewError::Expired));
        }
    }

    #[tokio::test]
    async fn expiry_is_checked_even_before_the_timer_runs_and_frees_idle_records() {
        let queue = Reviews::default();
        let expired = queue.issue_for(1, 42, Duration::ZERO).unwrap();
        assert_eq!(queue.take(&1, expired), Err(ReviewError::Expired));
        let queue = Reviews::default();
        let (sent, receiver) = oneshot::channel::<()>();
        queue.issue_for(1, sent, Duration::from_millis(5)).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(2), receiver)
            .await
            .unwrap()
            .is_err());
        assert!(queue.table.lock().unwrap().is_empty());
    }

    #[test]
    fn issuing_without_a_runtime_returns_a_diagnostic() {
        assert_eq!(
            Reviews::default().issue(1, 42),
            Err(ReviewError::Unavailable)
        );
    }
}
