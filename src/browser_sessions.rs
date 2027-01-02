//! Revocable browser-only sessions. The established actor bearer remains the
//! credential for CLI/MCP. A dashboard session binds to the exact authenticated
//! actor and cannot outlive the running process or its fixed time limit.
use anyhow::{Result, anyhow};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

pub(crate) const TTL: Duration = Duration::from_secs(3600);
const MANAGED_TTL: Duration = Duration::from_secs(900);
const MAX_SESSIONS: usize = 256;
const MAX_PER_ACTOR: usize = 16;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct SessionKey([u8; 32]);

impl SessionKey {
    pub(crate) fn parse(token: &str) -> Option<Self> {
        if token.len() != 64
            || !token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        Some(Self(Sha256::digest(token.as_bytes()).into()))
    }
}

struct Session {
    actor: String,
    expires: Instant,
    desktop: bool,
}

#[derive(Default)]
pub(crate) struct BrowserSessions(Mutex<BTreeMap<SessionKey, Session>>);

impl BrowserSessions {
    pub(crate) fn issue(&self, actor: &str) -> Result<Option<String>> {
        self.issue_at(actor, Instant::now())
    }

    pub(crate) fn issue_desktop(&self, actor: &str) -> Result<Option<String>> {
        self.issue_session(actor, Instant::now(), TTL, true)
    }

    pub(crate) fn issue_managed(&self, actor: &str) -> Result<Option<String>> {
        self.issue_session(actor, Instant::now(), MANAGED_TTL, false)
    }

    fn issue_at(&self, actor: &str, now: Instant) -> Result<Option<String>> {
        self.issue_session(actor, now, TTL, false)
    }

    fn issue_session(
        &self,
        actor: &str,
        now: Instant,
        ttl: Duration,
        desktop: bool,
    ) -> Result<Option<String>> {
        let mut sessions = self
            .0
            .lock()
            .map_err(|_| anyhow!("browser sessions unavailable"))?;
        sessions.retain(|_, session| session.expires > now);
        if sessions.len() >= MAX_SESSIONS
            || sessions
                .values()
                .filter(|session| session.actor == actor)
                .count()
                >= MAX_PER_ACTOR
        {
            return Ok(None);
        }
        let mut raw = [0u8; 32];
        getrandom::getrandom(&mut raw).map_err(|_| anyhow!("random source unavailable"))?;
        let token = raw
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let key = SessionKey::parse(&token).expect("generated token");
        if sessions.contains_key(&key) {
            return Err(anyhow!("browser sessions unavailable"));
        }
        sessions.insert(
            key,
            Session {
                actor: actor.to_owned(),
                expires: now + ttl,
                desktop,
            },
        );
        Ok(Some(token))
    }

    pub(crate) fn actor(&self, key: SessionKey) -> Option<String> {
        self.actor_at(key, Instant::now())
    }

    pub(crate) fn actor_on(&self, key: SessionKey, desktop: bool) -> Option<String> {
        let mut sessions = self.0.lock().ok()?;
        let now = Instant::now();
        sessions.retain(|_, session| session.expires > now);
        sessions
            .get(&key)
            .filter(|session| session.desktop == desktop)
            .map(|session| session.actor.clone())
    }

    fn actor_at(&self, key: SessionKey, now: Instant) -> Option<String> {
        let mut sessions = self.0.lock().ok()?;
        sessions.retain(|_, session| session.expires > now);
        sessions.get(&key).map(|session| session.actor.clone())
    }

    pub(crate) fn revoke(&self, key: SessionKey) -> Result<()> {
        self.0
            .lock()
            .map_err(|_| anyhow!("browser sessions unavailable"))?
            .remove(&key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_managed_session_releases_its_slot_at_the_manager_deadline() {
        let sessions = BrowserSessions::default();
        let now = Instant::now();
        let issue = |ttl| {
            let token = sessions
                .issue_session("operator", now, ttl, false)
                .unwrap()
                .unwrap();
            SessionKey::parse(&token).unwrap()
        };
        let managed = issue(MANAGED_TTL);
        let standalone = issue(TTL);
        assert!(sessions.actor_at(managed, now + MANAGED_TTL).is_none());
        assert!(sessions.actor_at(standalone, now + MANAGED_TTL).is_some());
    }

    #[test]
    fn sessions_are_actor_bound_expiring_revocable_and_bounded() {
        let sessions = BrowserSessions::default();
        let now = Instant::now();
        let first = sessions.issue_at("reader", now).unwrap().unwrap();
        let second = sessions.issue_at("operator", now).unwrap().unwrap();
        assert_ne!(first, second);
        let first = SessionKey::parse(&first).unwrap();
        let second = SessionKey::parse(&second).unwrap();
        assert_eq!(sessions.actor_at(first, now).as_deref(), Some("reader"));
        assert_eq!(sessions.actor_at(second, now).as_deref(), Some("operator"));
        sessions.revoke(first).unwrap();
        assert!(sessions.actor_at(first, now).is_none());
        assert_eq!(sessions.actor_at(second, now).as_deref(), Some("operator"));
        assert!(sessions.actor_at(second, now + TTL).is_none());
        for _ in 0..MAX_PER_ACTOR {
            assert!(sessions.issue_at("reader", now + TTL).unwrap().is_some());
        }
        assert!(sessions.issue_at("reader", now + TTL).unwrap().is_none());
        assert!(sessions.issue_at("operator", now + TTL).unwrap().is_some());
        assert!(
            sessions
                .issue_at("reader", now + TTL * 2)
                .unwrap()
                .is_some()
        );
        assert!(SessionKey::parse("bad").is_none());
    }
}
