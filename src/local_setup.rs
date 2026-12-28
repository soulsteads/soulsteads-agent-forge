use super::{
    Core, OwnerLogin, browser_account_busy, browser_account_refused, browser_account_unavailable,
};
use crate::settings::{ConfigError, refuse};
use anyhow::{Result, anyhow};
use axum::{
    Form, Json, Router,
    extract::{DefaultBodyLimit, OriginalUri, State, rejection::FormRejection},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

#[path = "../vendor/soulsteads-platform/local_registration.rs"]
mod registration;

pub(crate) struct LocalRegistration {
    pending: registration::Registration,
    port: u16,
}

impl LocalRegistration {
    pub(crate) fn publish(core: &Core, port: u16) -> Result<(Self, PathBuf)> {
        let ticket = core.browser_owner.issue_local(&core.store, &core.policy)?;
        let launcher = registration::publish(&core.home, port, &ticket, "forge")?;
        let pending = registration::Registration::load(&core.home, port, "forge")?
            .ok_or_else(|| anyhow!("Forge could not open the private setup launcher."))?;
        Ok((Self { pending, port }, launcher))
    }
}

pub async fn prepare_fresh_home(
    home: &Path,
    database_url: &str,
    setup_port: Option<u16>,
) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    use tokio_postgres::{Config, NoTls, config::Host};
    if rustix::process::geteuid().is_root() {
        return refuse("Fresh Forge setup is for a private user-owned home.");
    }
    match fs::symlink_metadata(home) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Ok(_) => {
            return refuse("Forge setup requires a new home. Use serve with your existing home.");
        }
        Err(error) => return Err(error.into()),
    }
    let config: Config = database_url
        .parse()
        .map_err(|_| ConfigError("Invalid local PostgreSQL connection settings.".into()))?;
    let local = matches!(config.get_hosts(), [Host::Tcp(host)] if matches!(host.as_str(), "127.0.0.1" | "::1"))
        && config.get_hostaddrs().is_empty()
        && config
            .get_dbname()
            .is_some_and(|name| !matches!(name, "postgres" | "template0" | "template1"));
    if !local {
        return refuse(
            "Set FORGE_DATABASE_URL to an empty dedicated PostgreSQL database on this computer.",
        );
    }
    let (client, connection) =
        tokio::time::timeout(std::time::Duration::from_secs(10), config.connect(NoTls))
            .await
            .map_err(|_| ConfigError("Local PostgreSQL did not respond.".into()))?
            .map_err(|_| {
                ConfigError("Could not connect to the local PostgreSQL database.".into())
            })?;
    let driver = tokio::spawn(connection);
    let unused = client
        .query_one(
            "SELECT NOT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname NOT IN ('public','information_schema') AND left(nspname,3) <> 'pg_') AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_class AS c JOIN pg_catalog.pg_namespace AS n ON c.relnamespace = n.oid WHERE n.nspname = 'public')",
            &[],
        )
        .await
        .map_err(|_| ConfigError("Forge could not verify that the local PostgreSQL database is empty.".into()))?
        .get::<_, bool>(0);
    drop(client);
    let _ = driver.await;
    if !unused {
        return refuse("Choose a dedicated empty PostgreSQL database for the new Forge home.");
    }
    if let Some(parent) = home.parent()
        && fs::symlink_metadata(parent).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        crate::safety::private_mkdir(parent)?;
    }
    fs::DirBuilder::new().mode(0o700).create(home)?;
    // Preparing a new PostgreSQL database includes first-run migrations.
    crate::core::init_new(home, Some(30), setup_port)
}

/// Find the port from a private launch file, then verify the entire document and expiry.
pub fn pending_setup_app(home: &Path) -> Option<(u16, PathBuf)> {
    let path = home.join(registration::FILE);
    let content = crate::safety::read_private(&path).ok()?;
    if content.len() > 4096 {
        return None;
    }
    let content = std::str::from_utf8(&content).ok()?;
    let (_, target) = content.split_once(r#"<form method="post" action="http://127.0.0.1:"#)?;
    let (port, _) = target.split_once(registration::PATH)?;
    let port = port.parse().ok()?;
    let registration = registration::Registration::load(home, port, "forge").ok()??;
    registration.pending().then_some((port, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn native_app_uses_only_the_current_private_forge_launcher() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
        let ticket = "fake-test-registration-proof-without-host-api-authority";
        let port = 18139;
        let path = registration::publish(&home, port, ticket, "forge").unwrap();
        assert_eq!(pending_setup_app(&home), Some((port, path.clone())));

        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(pending_setup_app(&home).is_none());
        fs::remove_file(&path).unwrap();
        registration::publish(&home, port, ticket, "workboard").unwrap();
        assert!(pending_setup_app(&home).is_none());
        fs::remove_file(&path).unwrap();
        registration::publish(&home, port, ticket, "forge").unwrap();
        let invite = registration::Registration::load(&home, port, "forge")
            .unwrap()
            .unwrap();
        assert!(invite.exchange(ticket).unwrap().is_some());
        assert!(pending_setup_app(&home).is_none());
    }
}

pub(crate) fn open_browser(path: &Path) {
    let opener = if cfg!(target_os = "macos") {
        Some("/usr/bin/open")
    } else if std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    {
        Some("xdg-open")
    } else {
        None
    };
    if let Some(opener) = opener {
        let _ = std::process::Command::new(opener).arg(path).spawn();
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Launch {
    ticket: String,
}

pub(crate) fn routes() -> Router<Arc<Core>> {
    Router::new()
        .route(
            registration::PATH,
            post(open).layer(DefaultBodyLimit::max(256)),
        )
        .route(
            "/api/browser/account/local",
            post(enroll).layer(DefaultBodyLimit::max(4096)),
        )
}

async fn open(
    State(core): State<Arc<Core>>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    launch: Result<Form<Launch>, FormRejection>,
) -> Response {
    let Some(local) = core.local_registration.get() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if uri.query().is_some()
        || uri.authority().is_some()
        || !registration::permits_open(
            local.pending.pending(),
            local.port,
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_bytes())),
        )
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let verify = core.clone();
    let eligible = tokio::task::spawn_blocking(move || {
        verify
            .browser_owner
            .mode(&verify.store)
            .is_ok_and(|mode| mode == "local_enrollment")
    })
    .await
    .unwrap_or(false);
    if eligible
        && let Ok(Form(launch)) = launch
        && let Ok(Some(grant)) = local.pending.exchange(&launch.ticket)
    {
        return Html(include_str!("../assets/dashboard.html").replacen(
            "<head>",
            &format!("<head><meta name=\"soulsteads-local-registration\" content=\"{grant}\">"),
            1,
        ))
        .into_response();
    }
    (StatusCode::GONE, Html("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Forge setup</title><link rel=\"stylesheet\" href=\"/assets/forge-base.css\"><main><h1>Forge setup link is unavailable</h1><p>The link may have expired or already been used.</p><a href=\"/\">Open Forge sign-in</a></main></html>")).into_response()
}

async fn enroll(
    State(core): State<Arc<Core>>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    Json(body): Json<OwnerLogin>,
) -> Response {
    let Some(local) = core.local_registration.get() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let host = format!("127.0.0.1:{}", local.port);
    let origin = format!("http://{host}");
    let exact = |name, value: &str| {
        let mut headers = headers.get_all(name).iter();
        headers
            .next()
            .is_some_and(|header| header.as_bytes() == value.as_bytes())
            && headers.next().is_none()
    };
    if uri.query().is_some()
        || uri.authority().is_some()
        || !exact(header::HOST, &host)
        || !exact(header::ORIGIN, &origin)
        || headers.contains_key(header::AUTHORIZATION)
        || headers.keys().any(|header| {
            let name = header.as_str();
            matches!(
                name,
                "forwarded"
                    | "via"
                    | "x-real-ip"
                    | "x-original-host"
                    | "x-original-url"
                    | "x-rewrite-url"
                    | "x-workspace-user"
            ) || name.starts_with("x-forwarded-")
        })
    {
        return browser_account_refused();
    }
    let mut grants = headers.get_all("x-forge-local-registration").iter();
    let Some(grant) = grants.next().and_then(|header| header.to_str().ok()) else {
        return browser_account_refused();
    };
    if grants.next().is_some() {
        return browser_account_refused();
    }
    let Some(ticket) = local.pending.proof(grant) else {
        return browser_account_refused();
    };
    let verify = core.clone();
    match tokio::task::spawn_blocking(move || {
        verify.browser_owner.attempt(|| {
            verify.browser_owner.enroll_local(
                &verify.store,
                &verify.policy,
                &ticket,
                &body.username,
                &body.password,
            )
        })
    })
    .await
    {
        Ok(Ok(Some(true))) => {
            local.pending.finish();
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(Ok(Some(false))) => browser_account_refused(),
        Ok(Ok(None)) => browser_account_busy(),
        _ => browser_account_unavailable(),
    }
}
