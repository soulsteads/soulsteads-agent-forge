use crate::core::{Core, Denied, Invalid};
use crate::settings::Settings;
use anyhow::Result;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{Html, IntoResponse, Response},
    routing::{any, get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{net::SocketAddr, sync::Arc};
#[path = "local_setup.rs"]
mod local_setup;
pub(crate) use local_setup::LocalRegistration;
pub use local_setup::{pending_setup_app, prepare_fresh_home};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    method: String,
    #[serde(default)]
    params: serde_json::Map<String, Value>,
}
fn text<'a>(p: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a str> {
    p.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| Invalid("required string parameter missing").into())
}
fn tag_list(v: &Value) -> Result<Vec<String>> {
    v.as_array()
        .ok_or(Invalid("tags must be an array of strings"))?
        .iter()
        .map(|t| {
            t.as_str()
                .map(str::to_owned)
                .ok_or_else(|| Invalid("tags must be an array of strings").into())
        })
        .collect()
}
fn int(p: &serde_json::Map<String, Value>, key: &str) -> Result<Option<i64>> {
    p.get(key)
        .map(|v| {
            v.as_i64()
                .ok_or_else(|| anyhow::Error::from(Invalid("numeric parameter must be an integer")))
        })
        .transpose()
}
async fn dispatch(core: &Arc<Core>, actor: &str, request: Request) -> Result<Value> {
    let p = &request.params;
    let allowed: &[&str] = match request.method.as_str() {
        "snapshot" | "runners" => &[],
        "work" => &["work_id"],
        "validate" => &["definition"],
        "runs" => &["work_id", "status", "limit", "before"],
        "register" => &["work_id", "definition"],
        "enable" => &["work_id", "enabled"],
        "run" => &["work_id", "key", "params"],
        "inspect" => &["run_id", "effect_id", "step_id"],
        "cancel" => &["run_id"],
        "retry" => &["run_id", "key"],
        "reconcile" => &[
            "run_id",
            "decision",
            "note",
            "output",
            "settled",
            "effect_id",
        ],
        "schedule" => &["name", "work_id", "cron", "tz", "params", "tags"],
        "schedule_update" => &[
            "name",
            "cron",
            "tz",
            "enabled",
            "params",
            "tags",
            "expected_snapshot",
        ],
        "schedules" => &["tag"],
        "schedule_action" => &["name", "action"],
        "schedule_occurrences" => &["name", "limit"],
        "schedule_show" => &["name", "limit"],
        "schedule_preview" => &["cron", "tz", "count"],
        "queues" => &["queue", "limit"],
        "schedule_trigger" => &["name"],
        "overview" | "schedule_stats" | "skills" | "settings" | "providers" | "backups" => &[],
        "agents" => &["limit"],
        "run_logs" => &["run_id", "source", "after", "limit"],
        "approvals" => &["state", "limit"],
        "approve" | "reject" => &["approval_id", "note"],
        "skill_show" => &["name"],
        "settings_set" => &["key", "value"],
        "provider_set" => &["kind", "name", "definition"],
        "provider_remove" => &["kind", "name"],
        "backup_start" => &["name"],
        "subagent_spawn" => &[
            "profile",
            "prompt",
            "instructions",
            "key",
            "permissions",
            "output_schema",
        ],
        "subagent_poll" => &["run_id", "max_bytes"],
        "subagent_list" => &["limit"],
        "subagent_cancel" => &["run_id"],
        "doctor" => &[],
        "runner_test" => &["name"],
        "definitions_export" => &[],
        "definitions_import" => &["document", "replace", "dry_run"],
        "service" => &["action", "name", "env_file", "start"],
        "plugin_list" | "plugin_tools" => &[],
        "plugin_show" => &["id", "check"],
        "plugin_install" => &["source", "dry_run", "path", "manifest_sha256"],
        "plugin_enable" | "plugin_disable" | "plugin_uninstall" => &["id"],
        "plugin_run" => &["id", "command"],
        "plugin_mcp" => &["tool", "arguments"],
        _ => return Err(Invalid("unknown operation").into()),
    };
    if p.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(Invalid("unsupported or authority-forging parameters").into());
    }
    match request.method.as_str() {
        "snapshot" => core.snapshot(actor).await,
        "runners" => core.runners(actor).await,
        "work" => {
            core.permit(actor, "read", None)?;
            core.work(actor, text(p, "work_id")?)
        }
        "validate" => core.validate_only(
            actor,
            p.get("definition").ok_or(Invalid("definition missing"))?,
        ),
        "runs" => {
            let optional = |key| p.get(key).map(|_| text(p, key)).transpose();
            core.search_runs(
                actor,
                optional("work_id")?,
                optional("status")?,
                p.get("limit")
                    .map(|v| v.as_i64().ok_or(Invalid("limit must be an integer")))
                    .transpose()?,
                optional("before")?,
            )
            .await
        }
        "register" => core.register(
            actor,
            text(p, "work_id")?,
            p.get("definition")
                .cloned()
                .ok_or(Invalid("definition missing"))?,
        ),
        "enable" => core.enable(
            actor,
            text(p, "work_id")?,
            p.get("enabled")
                .and_then(Value::as_bool)
                .ok_or(Invalid("enabled must be boolean"))?,
        ),
        "run" => {
            core.run_with_params(
                actor,
                text(p, "work_id")?,
                text(p, "key")?,
                None,
                p.get("params").cloned(),
            )
            .await
        }
        "inspect" => {
            core.inspect_selected(
                actor,
                text(p, "run_id")?,
                p.get("effect_id")
                    .map(|_| text(p, "effect_id"))
                    .transpose()?,
                p.get("step_id")
                    .map(|v| {
                        v.as_i64()
                            .filter(|id| *id >= 0)
                            .ok_or(Invalid("step_id must be a nonnegative integer"))
                    })
                    .transpose()?,
            )
            .await
        }
        "cancel" => core.cancel(actor, text(p, "run_id")?).await,
        "retry" => core.retry(actor, text(p, "run_id")?, text(p, "key")?).await,
        "reconcile" => {
            core.reconcile_selected(
                actor,
                text(p, "run_id")?,
                text(p, "decision")?,
                text(p, "note")?,
                p.get("output").cloned().unwrap_or(Value::Null),
                p.get("settled").and_then(Value::as_bool).unwrap_or(false),
                p.get("effect_id")
                    .map(|_| text(p, "effect_id"))
                    .transpose()?,
            )
            .await
        }
        "schedule" => {
            core.schedule_tagged(
                actor,
                text(p, "name")?,
                text(p, "work_id")?,
                text(p, "cron")?,
                text(p, "tz")?,
                p.get("params").cloned(),
                p.get("tags").map(tag_list).transpose()?,
            )
            .await
        }
        "schedule_update" => {
            core.schedule_update(
                actor,
                text(p, "name")?,
                crate::schedule_edit::ScheduleEdit {
                    expected_snapshot: p
                        .get("expected_snapshot")
                        .map(|_| {
                            let snapshot = text(p, "expected_snapshot")?;
                            if snapshot.len() != 64
                                || !snapshot.bytes().all(|b| b.is_ascii_hexdigit())
                            {
                                return Err(
                                    Invalid("expected_snapshot must be a SHA-256 digest").into()
                                );
                            }
                            Ok::<_, anyhow::Error>(snapshot.to_owned())
                        })
                        .transpose()?,
                    cron: p
                        .get("cron")
                        .map(|_| text(p, "cron").map(str::to_owned))
                        .transpose()?,
                    tz: p
                        .get("tz")
                        .map(|_| text(p, "tz").map(str::to_owned))
                        .transpose()?,
                    enabled: p
                        .get("enabled")
                        .map(|v| v.as_bool().ok_or(Invalid("enabled must be boolean")))
                        .transpose()?,
                    params: p.get("params").map(
                        |v| {
                            if v.is_null() { None } else { Some(v.clone()) }
                        },
                    ),
                    tags: p.get("tags").map(tag_list).transpose()?,
                },
            )
            .await
        }
        "schedules" => {
            core.schedules_tagged(actor, p.get("tag").map(|_| text(p, "tag")).transpose()?)
                .await
        }
        "schedule_action" => {
            core.schedule_action(actor, text(p, "name")?, text(p, "action")?)
                .await
        }
        "schedule_occurrences" => {
            core.schedule_occurrences(
                actor,
                text(p, "name")?,
                p.get("limit")
                    .map(|v| v.as_i64().ok_or(Invalid("limit must be an integer")))
                    .transpose()?,
            )
            .await
        }
        "schedule_show" => {
            core.schedule_show(
                actor,
                text(p, "name")?,
                p.get("limit")
                    .map(|v| v.as_i64().ok_or(Invalid("limit must be an integer")))
                    .transpose()?,
            )
            .await
        }
        "schedule_preview" => core.schedule_preview(
            actor,
            text(p, "cron")?,
            text(p, "tz")?,
            p.get("count")
                .map(|v| v.as_i64().ok_or(Invalid("count must be an integer")))
                .transpose()?,
        ),
        "schedule_trigger" => core.schedule_trigger(actor, text(p, "name")?).await,
        "queues" => {
            core.queues(
                actor,
                p.get("queue").map(|_| text(p, "queue")).transpose()?,
                p.get("limit")
                    .map(|v| v.as_i64().ok_or(Invalid("limit must be an integer")))
                    .transpose()?,
            )
            .await
        }
        "overview" => core.overview(actor).await,
        "agents" => core.agents(actor, int(p, "limit")?).await,
        "schedule_stats" => core.schedule_stats(actor).await,
        "run_logs" => {
            core.run_logs(
                actor,
                text(p, "run_id")?,
                p.get("source").map(|_| text(p, "source")).transpose()?,
                int(p, "after")?,
                int(p, "limit")?,
            )
            .await
        }
        "approvals" => {
            core.approvals(
                actor,
                p.get("state").map(|_| text(p, "state")).transpose()?,
                int(p, "limit")?,
            )
            .await
        }
        "approve" | "reject" => {
            core.approval_decide(
                actor,
                text(p, "approval_id")?,
                &request.method,
                text(p, "note")?,
            )
            .await
        }
        "skills" => core.skills(actor),
        "skill_show" => core.skill_show(actor, text(p, "name")?),
        "settings" => core.settings_view(actor),
        "settings_set" => core.settings_set(
            actor,
            text(p, "key")?,
            p.get("value")
                .ok_or(Invalid("value missing; use null to unset"))?,
        ),
        "providers" => core.providers(actor).await,
        "provider_set" => core.provider_set(
            actor,
            text(p, "kind")?,
            text(p, "name")?,
            p.get("definition").ok_or(Invalid("definition missing"))?,
        ),
        "provider_remove" => core.provider_remove(actor, text(p, "kind")?, text(p, "name")?),
        "backups" => core.backups(actor),
        "backup_start" => {
            core.backup_start(actor, p.get("name").map(|_| text(p, "name")).transpose()?)
                .await
        }
        "subagent_spawn" => {
            let optional = |key: &str| p.get(key).map(|_| text(p, key)).transpose();
            core.subagent_spawn(
                actor,
                crate::subagents::Spawn {
                    profile: text(p, "profile")?,
                    prompt: text(p, "prompt")?,
                    instructions: optional("instructions")?,
                    key: text(p, "key")?,
                    permissions: optional("permissions")?,
                    schema: p.get("output_schema"),
                },
            )
            .await
        }
        "subagent_poll" => {
            core.subagent_poll(actor, text(p, "run_id")?, int(p, "max_bytes")?)
                .await
        }
        "subagent_list" => core.subagent_list(actor, int(p, "limit")?).await,
        "subagent_cancel" => core.subagent_cancel(actor, text(p, "run_id")?).await,
        "doctor" => core.doctor(actor).await,
        "runner_test" => core.runner_test(actor, text(p, "name")?).await,
        "definitions_export" => core.definitions_export(actor).await,
        "definitions_import" => {
            core.definitions_import(
                actor,
                p.get("document").ok_or(Invalid("document missing"))?,
                p.get("replace").and_then(Value::as_bool).unwrap_or(false),
                p.get("dry_run").and_then(Value::as_bool).unwrap_or(false),
            )
            .await
        }
        "service" => {
            core.service(
                actor,
                text(p, "action")?,
                p.get("name").map(|_| text(p, "name")).transpose()?,
                p.get("env_file").map(|_| text(p, "env_file")).transpose()?,
                p.get("start").and_then(Value::as_bool).unwrap_or(false),
            )
            .await
        }
        "plugin_list" => core.plugins_list(actor),
        "plugin_tools" => core.plugin_tools(actor),
        "plugin_show" => {
            core.plugin_show(
                actor,
                text(p, "id")?,
                p.get("check").and_then(Value::as_bool).unwrap_or(false),
            )
            .await
        }
        "plugin_install" => {
            core.plugin_install_with(
                actor,
                text(p, "source")?,
                p.get("dry_run")
                    .map(|v| v.as_bool().ok_or(Invalid("dry_run must be boolean")))
                    .transpose()?
                    .unwrap_or(false),
                p.get("path").map(|_| text(p, "path")).transpose()?,
                p.get("manifest_sha256")
                    .map(|_| text(p, "manifest_sha256"))
                    .transpose()?,
                None,
            )
            .await
        }
        "plugin_enable" => core.plugin_enable(actor, text(p, "id")?).await,
        "plugin_disable" => core.plugin_disable(actor, text(p, "id")?).await,
        "plugin_uninstall" => core.plugin_uninstall(actor, text(p, "id")?).await,
        "plugin_run" => {
            let command: Vec<String> = p
                .get("command")
                .and_then(Value::as_array)
                .ok_or(Invalid("command must be an array of strings"))?
                .iter()
                .map(|v| v.as_str().map(str::to_owned))
                .collect::<Option<_>>()
                .ok_or(Invalid("command must be an array of strings"))?;
            core.plugin_run(actor, text(p, "id")?, &command).await
        }
        "plugin_mcp" => {
            core.plugin_mcp(
                actor,
                text(p, "tool")?,
                p.get("arguments").cloned().unwrap_or_else(|| json!({})),
            )
            .await
        }
        _ => unreachable!(),
    }
}
/// Status and message of a failed operation; never includes internal detail.
fn failure(error: &anyhow::Error) -> (StatusCode, String) {
    if error.is::<BrowserSessionEnded>() {
        (StatusCode::UNAUTHORIZED, error.to_string())
    } else if let Some(e) = error.downcast_ref::<Denied>() {
        (StatusCode::FORBIDDEN, {
            let _ = e;
            error.to_string()
        })
    } else if error.is::<crate::schedule_edit::ScheduleEditConflict>() {
        (StatusCode::CONFLICT, error.to_string())
    } else if let Some(e) = error.downcast_ref::<Invalid>() {
        (StatusCode::BAD_REQUEST, e.0.to_owned())
    } else if error.is::<crate::work_input::InvalidWorkInput>()
        || error.is::<crate::core::InvalidFlow>()
    {
        (StatusCode::BAD_REQUEST, error.to_string())
    } else if let Some(e) = error.downcast_ref::<crate::plugin_registry::PluginError>() {
        (StatusCode::BAD_REQUEST, e.0.clone())
    } else if let Some(e) = error.downcast_ref::<crate::settings::ConfigError>() {
        // Configuration refusals name a setting, never a value.
        (StatusCode::BAD_REQUEST, e.0.clone())
    } else if let Some(e) = error.downcast_ref::<crate::plugin_manifest::ManifestError>() {
        (StatusCode::BAD_REQUEST, e.to_string())
    } else if let Some(crate::dbos::admission::Error::Invalid(reason)) =
        error.downcast_ref::<crate::dbos::admission::Error>()
    {
        (StatusCode::BAD_REQUEST, (*reason).to_owned())
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "Service unavailable; inspect scoped state and operator configuration".to_owned(),
        )
    }
}
fn bearer(core: &Core, headers: &HeaderMap) -> Result<String> {
    let token = headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(Denied("Bearer authentication required"))?;
    core.actor(token)
}
// A browser session has its own authorization scheme. It is intentionally
// accepted only at dashboard HTTP routes, never by authorize_mcp or CLI bearer checks.
#[derive(Debug)]
struct BrowserSessionEnded;
impl std::fmt::Display for BrowserSessionEnded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Browser session ended; sign in again")
    }
}
impl std::error::Error for BrowserSessionEnded {}

fn session_key(headers: &HeaderMap) -> Option<(crate::browser_sessions::SessionKey, bool)> {
    let authorization = headers.get("authorization")?.to_str().ok()?;
    let (token, desktop) = match authorization.strip_prefix(crate::desktop_browser::INTERNAL_SCHEME)
    {
        Some(token) => (token, true),
        None => (authorization.strip_prefix("ForgeSession ")?, false),
    };
    Some((crate::browser_sessions::SessionKey::parse(token)?, desktop))
}

pub(crate) fn browser_actor(
    core: &Core,
    headers: &HeaderMap,
) -> Option<(crate::browser_sessions::SessionKey, String)> {
    let (key, desktop) = session_key(headers)?;
    Some((key, core.browser_sessions.actor_on(key, desktop)?))
}

fn dashboard_actor(
    core: &Core,
    headers: &HeaderMap,
) -> Result<(String, Option<crate::browser_sessions::SessionKey>)> {
    if headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|value| {
            value.starts_with("ForgeSession ")
                || value.starts_with(crate::desktop_browser::INTERNAL_SCHEME)
        })
    {
        let (key, actor) = browser_actor(core, headers).ok_or(BrowserSessionEnded)?;
        return Ok((actor, Some(key)));
    }
    Ok((bearer(core, headers)?, None))
}

fn browser_session_response(
    scope: Option<crate::desktop_session::DesktopRequest<'_>>,
    token: String,
) -> Response {
    let expires = crate::browser_sessions::TTL;
    let Some(scope) = scope else {
        return Json(json!({"session":token,"expires_in_seconds":expires.as_secs()}))
            .into_response();
    };
    let Some((binding, cookie)) = scope.issue(&token, expires) else {
        return browser_account_unavailable();
    };
    let mut response =
        Json(json!({"desktop_session":binding,"expires_in_seconds":expires.as_secs()}))
            .into_response();
    crate::desktop_browser::cookie(&mut response, cookie);
    response
}

async fn browser_session_start(
    State(core): State<Arc<Core>>,
    axum::Extension(listener): axum::Extension<crate::desktop_browser::Listener>,
    headers: HeaderMap,
) -> Response {
    let Ok(actor) = bearer(&core, &headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error":"Actor credential not accepted"})),
        )
            .into_response();
    };
    let scope = crate::desktop_browser::scope(listener, "POST", &headers);
    let session = if scope.is_some() {
        core.browser_sessions.issue_desktop(&actor)
    } else {
        core.browser_sessions.issue(&actor)
    };
    match session {
        Ok(Some(token)) => browser_session_response(scope, token),
        Ok(None) => (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error":"Too many browser sessions; sign out of another tab or wait for expiry"}))).into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"Browser sign-in unavailable"}))).into_response(),
    }
}

async fn browser_session_resume(
    State(core): State<Arc<Core>>,
    axum::Extension(listener): axum::Extension<crate::desktop_browser::Listener>,
    headers: HeaderMap,
) -> Response {
    let resumed = crate::desktop_browser::scope(listener, "GET", &headers)
        .and_then(|scope| scope.resume())
        .and_then(|(token, binding)| {
            let key = crate::browser_sessions::SessionKey::parse(token)?;
            core.browser_sessions.actor_on(key, true)?;
            Some(binding)
        });
    match resumed {
        Some(binding) => Json(json!({"desktop_session":binding})).into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerEnrollment {
    code: String,
    username: String,
    password: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerLogin {
    username: String,
    password: String,
}
fn browser_account_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error":"Browser account unavailable"})),
    )
        .into_response()
}
fn browser_account_refused() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error":"Browser credentials or enrollment not accepted"})),
    )
        .into_response()
}
fn browser_account_busy() -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({"error":"Wait a moment before trying again"})),
    )
        .into_response()
}
async fn browser_account_mode(State(core): State<Arc<Core>>) -> Response {
    match core.browser_owner.mode(&core.store) {
        Ok(mode) => Json(json!({"mode":mode})).into_response(),
        Err(_) => browser_account_unavailable(),
    }
}
async fn browser_owner_enroll(
    State(core): State<Arc<Core>>,
    Json(body): Json<OwnerEnrollment>,
) -> Response {
    let result = tokio::task::spawn_blocking(move || {
        core.browser_owner.attempt(|| {
            core.browser_owner.enroll(
                &core.store,
                &core.policy,
                &body.code,
                &body.username,
                &body.password,
            )
        })
    })
    .await;
    match result {
        Ok(Ok(Some(true))) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(Some(false))) => browser_account_refused(),
        Ok(Ok(None)) => browser_account_busy(),
        _ => browser_account_unavailable(),
    }
}
async fn browser_owner_login(
    State(core): State<Arc<Core>>,
    axum::Extension(listener): axum::Extension<crate::desktop_browser::Listener>,
    headers: HeaderMap,
    Json(body): Json<OwnerLogin>,
) -> Response {
    let scope = crate::desktop_browser::scope(listener, "POST", &headers);
    let desktop = scope.is_some();
    let result = tokio::task::spawn_blocking(move || {
        core.browser_owner.attempt(|| {
            let Some(actor) = core.browser_owner.login(
                &core.store,
                &core.policy,
                &body.username,
                &body.password,
            )?
            else {
                return Ok(None);
            };
            if desktop {
                core.browser_sessions.issue_desktop(&actor)
            } else {
                core.browser_sessions.issue(&actor)
            }
        })
    })
    .await;
    match result {
        Ok(Ok(Some(Some(token)))) => browser_session_response(scope, token),
        Ok(Ok(Some(None))) => browser_account_refused(),
        Ok(Ok(None)) => browser_account_busy(),
        _ => browser_account_unavailable(),
    }
}
async fn browser_session_end(
    State(core): State<Arc<Core>>,
    axum::Extension(listener): axum::Extension<crate::desktop_browser::Listener>,
    headers: HeaderMap,
) -> Response {
    let Some((key, desktop)) = session_key(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if core.browser_sessions.actor(key).is_some()
        && core.browser_sessions.actor_on(key, desktop).is_none()
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let session = core.browser_sessions.revoke(key);
    let reviews = core.storage_reviews.revoke(&key);
    if session.is_ok() && reviews.is_ok() {
        let mut response = StatusCode::NO_CONTENT.into_response();
        if desktop && let Some(scope) = crate::desktop_browser::scope(listener, "DELETE", &headers)
        {
            crate::desktop_browser::cookie(&mut response, scope.clear());
        }
        response
    } else {
        StatusCode::SERVICE_UNAVAILABLE.into_response()
    }
}

pub(crate) async fn invoke_mcp(
    core: &Arc<Core>,
    actor: &str,
    method: &str,
    params: Value,
) -> std::result::Result<Value, String> {
    let params = match params {
        Value::Object(params) => params,
        _ => return Err("Forge tool parameters must be an object".into()),
    };
    dispatch(
        core,
        actor,
        Request {
            method: method.into(),
            params,
        },
    )
    .await
    .map_err(|error| failure(&error).1)
}

async fn authorize_mcp(
    State(core): State<Arc<Core>>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let Ok(actor) = bearer(&core, request.headers()) else {
        return (
            StatusCode::UNAUTHORIZED,
            [(axum::http::header::WWW_AUTHENTICATE, "Bearer")],
            "Forge bearer authentication required",
        )
            .into_response();
    };
    request
        .headers_mut()
        .remove(axum::http::header::AUTHORIZATION);
    request
        .extensions_mut()
        .insert(crate::mcp::Principal(actor));
    next.run(request).await
}

/// `/api/plugins/<id>/<route>`: the same bearer authentication as `/api`, then only
/// routes and methods the plugin's manifest declares, with its declared body limit.
async fn plugin_http(
    managed: Option<axum::Extension<crate::manager_access::Proof>>,
    State(core): State<Arc<Core>>,
    Path((id, rest)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Some(axum::Extension(proof)) = managed
        && !proof.authorized().await
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let result = async {
        let (actor, _) = dashboard_actor(&core, &headers)?;
        core.plugin_api(
            &actor,
            &id,
            method.as_str(),
            &rest,
            uri.query().unwrap_or(""),
            &body,
        )
        .await
    }
    .await;
    match result {
        Ok(reply) => {
            let mut response = Response::new(axum::body::Body::from(reply.body));
            *response.status_mut() =
                StatusCode::from_u16(reply.status).unwrap_or(StatusCode::BAD_GATEWAY);
            for (name, value) in reply.headers {
                if let (Ok(name), Ok(value)) = (
                    axum::http::HeaderName::from_bytes(name.as_bytes()),
                    axum::http::HeaderValue::from_str(&value),
                ) {
                    response.headers_mut().insert(name, value);
                }
            }
            let extra = response.headers_mut();
            extra.insert("x-content-type-options", "nosniff".parse().expect("static"));
            extra
                .entry("cache-control")
                .or_insert("no-store".parse().expect("static"));
            response
        }
        Err(error) => {
            let (status, message) = failure(&error);
            (status, Json(json!({"error":message}))).into_response()
        }
    }
}
/// Plugin dashboard assets: only declared assets of an enabled plugin, served from
/// the digest-verified release bytes with a restrictive same-origin policy.
async fn plugin_asset(
    State(core): State<Arc<Core>>,
    Path((id, path)): Path<(String, String)>,
) -> Response {
    match core.plugin_asset(&id, &path).await {
        Ok((kind, bytes)) => (
            [
                (axum::http::header::CONTENT_TYPE, kind),
                (
                    axum::http::header::CONTENT_SECURITY_POLICY,
                    "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
                ),
                (axum::http::header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (axum::http::header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}
/// `POST /api/stream` `{"run_id":...}`: the authenticated live event stream of one run
/// (server-sent events over a fetch response). The bearer token travels in the
/// `Authorization` header like every other call, never in a URL.
async fn stream(
    State(core): State<Arc<Core>>,
    headers: HeaderMap,
    Json(body): Json<StreamRequest>,
) -> Response {
    let opened = (|| -> Result<Option<crate::browser_sessions::SessionKey>> {
        let (actor, session) = dashboard_actor(&core, &headers)?;
        core.owned(&actor, &body.run_id)?;
        Ok(session)
    })();
    let session = match opened {
        Ok(session) => session,
        Err(error) => {
            let (status, message) = failure(&error);
            return (status, Json(json!({"ok":false,"error":message}))).into_response();
        }
    };
    let authorizer = core.clone();
    let events = futures::stream::unfold(
        (
            crate::run_logs::RunStream::new(core, body.run_id),
            authorizer,
            session,
        ),
        |(mut state, authorizer, session)| async move {
            let active =
                || session.is_none_or(|key| authorizer.browser_sessions.actor(key).is_some());
            let bytes: Vec<u8> = loop {
                if !active() {
                    return None;
                }
                let batch = state.next_batch().await?;
                // A session can end while the polling interval is waiting.
                if !active() {
                    return None;
                }
                if !batch.is_empty() {
                    break batch.iter().flat_map(|b| b.to_vec()).collect();
                }
            };
            Some((
                Ok::<_, std::convert::Infallible>(Bytes::from(bytes)),
                (state, authorizer, session),
            ))
        },
    );
    let mut response = Response::new(axum::body::Body::from_stream(events));
    let head = response.headers_mut();
    head.insert(
        axum::http::header::CONTENT_TYPE,
        "text/event-stream; charset=utf-8".parse().expect("static"),
    );
    head.insert(
        axum::http::header::CACHE_CONTROL,
        "no-store".parse().expect("static"),
    );
    head.insert("x-accel-buffering", "no".parse().expect("static"));
    response
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StreamRequest {
    run_id: String,
}
async fn api(
    State(core): State<Arc<Core>>,
    managed: Option<axum::Extension<crate::manager_access::Proof>>,
    headers: HeaderMap,
    Json(body): Json<Request>,
) -> Response {
    if let Some(axum::Extension(proof)) = managed
        && !proof.authorized().await
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let result = async {
        let (actor, _) = dashboard_actor(&core, &headers)?;
        dispatch(&core, &actor, body).await
    }
    .await;
    match result {
        Ok(result) => Json(json!({"ok":true,"result":result})).into_response(),
        Err(error) => {
            let (status, message) = failure(&error);
            (status, Json(json!({"ok":false,"error":message}))).into_response()
        }
    }
}
/// The dashboard's static assets, compiled in: no build step and no filesystem access.
const ASSETS: &[(&str, &str, &str)] = &[
    (
        "config-storage.js",
        "text/javascript; charset=utf-8",
        include_str!("../vendor/soulsteads-platform/config-storage.js"),
    ),
    (
        "config-storage.css",
        "text/css; charset=utf-8",
        include_str!("../vendor/soulsteads-platform/config-storage.css"),
    ),
    (
        "favicon.svg",
        "image/svg+xml",
        include_str!("../assets/favicon.svg"),
    ),
    (
        "forge-core.js",
        "text/javascript; charset=utf-8",
        include_str!("../assets/forge-core.js"),
    ),
    (
        "forge-ui.js",
        "text/javascript; charset=utf-8",
        include_str!("../assets/forge-ui.js"),
    ),
    (
        "forge-views.js",
        "text/javascript; charset=utf-8",
        include_str!("../assets/forge-views.js"),
    ),
    (
        "forge-ui.css",
        "text/css; charset=utf-8",
        include_str!("../assets/forge-ui.css"),
    ),
    (
        "forge-base.css",
        "text/css; charset=utf-8",
        include_str!("../assets/forge-base.css"),
    ),
];
async fn static_asset(Path(name): Path<String>) -> Response {
    match ASSETS.iter().find(|(file, ..)| *file == name) {
        Some((_, kind, body)) => {
            ([(axum::http::header::CONTENT_TYPE, *kind)], *body).into_response()
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}
/// Restrictive same-origin policy for every dashboard response: scripts and styles
/// only from this origin (the page has no inline script or style), no framing, no
/// MIME sniffing, no referrer and no caching of API answers. A response that already
/// carries its own policy (plugin assets) keeps it.
pub(crate) const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
async fn security_headers<B>(mut response: axum::http::Response<B>) -> axum::http::Response<B> {
    use axum::http::header::{
        CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
    };
    let headers = response.headers_mut();
    if headers
        .get(CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"text/html"))
    {
        headers.insert(
            "x-soulsteads-product",
            axum::http::HeaderValue::from_static("forge"),
        );
    }
    headers
        .entry(CONTENT_SECURITY_POLICY)
        .or_insert(axum::http::HeaderValue::from_static(CSP));
    headers.insert(X_CONTENT_TYPE_OPTIONS, "nosniff".parse().expect("static"));
    headers.insert("x-frame-options", "DENY".parse().expect("static"));
    headers.insert("referrer-policy", "no-referrer".parse().expect("static"));
    headers.insert(
        "cross-origin-opener-policy",
        "same-origin".parse().expect("static"),
    );
    headers
        .entry(CACHE_CONTROL)
        .or_insert(axum::http::HeaderValue::from_static("no-store"));
    response
}
/// Every HTTP route of the service (also used by tests against a real listener).
#[cfg(test)]
pub(crate) fn router(core: Arc<Core>) -> Router {
    router_with_desktop(core, None)
}

#[cfg(test)]
pub(crate) fn router_with_desktop(core: Arc<Core>, desktop_port: Option<u16>) -> Router {
    router_with_ui(core, desktop_port, true)
}

pub(crate) fn router_with_ui(core: Arc<Core>, desktop_port: Option<u16>, web_ui: bool) -> Router {
    // Keep service endpoints and their existing authorization independent of the
    // dashboard. In particular signed GitHub event previews are not browser UI.
    let routes = Router::new()
        .route("/api", post(api))
        .route("/hooks/github", post(crate::github_hooks::receive))
        .route("/api/stream", post(stream))
        .route("/api/plugins/{id}/{*rest}", any(plugin_http));
    let routes = if web_ui {
        routes
            .route(
                "/",
                get(|| async { Html(include_str!("../assets/dashboard.html")) }),
            )
            .route("/assets/{name}", get(static_asset))
            .route("/api/settings/storage", get(crate::storage_web::status))
            .route(
                "/api/settings/storage/preview",
                post(crate::storage_web::preview),
            )
            .route(
                "/api/settings/storage/apply",
                post(crate::storage_web::apply),
            )
            .route(
                "/api/settings/storage/cancel",
                post(crate::storage_web::cancel),
            )
            .route(
                "/api/browser/session",
                get(browser_session_resume)
                    .post(browser_session_start)
                    .delete(browser_session_end),
            )
            .route(
                "/api/browser/account",
                get(browser_account_mode).post(browser_owner_enroll),
            )
            .route("/api/browser/account/login", post(browser_owner_login))
            .merge(local_setup::routes())
            .route("/plugins/{id}/assets/{*path}", get(plugin_asset))
    } else {
        routes
    };
    let routes = routes.with_state(core.clone());
    let routes = if let Some(server) = core.settings.get().map(|settings| &settings.server)
        && server.mcp_http
    {
        routes.merge(
            crate::mcp::http(core.clone(), server.host)
                .route_layer(axum::middleware::from_fn_with_state(core, authorize_mcp)),
        )
    } else {
        routes
    };
    routes
        .layer(axum::middleware::from_fn_with_state(
            crate::desktop_browser::Listener(if web_ui { desktop_port } else { None }),
            crate::desktop_browser::authenticate,
        ))
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(axum::middleware::map_response(security_headers))
}

pub async fn serve(settings: Settings, policy: crate::core::Policy) -> Result<()> {
    serve_with_browser_owner(settings, policy, None).await
}
/// The only enrollment issuance surface: an explicitly selected actor at
/// foreground startup, on a terminal. No network request can issue a code.
pub async fn serve_with_browser_owner(
    settings: Settings,
    policy: crate::core::Policy,
    actor: Option<String>,
) -> Result<()> {
    serve_with_browser_owner_ui(settings, policy, actor, true).await
}

/// Start Forge with optional dashboard pages; API and MCP access remain available.
pub async fn serve_with_browser_owner_ui(
    settings: Settings,
    policy: crate::core::Policy,
    actor: Option<String>,
    web_ui: bool,
) -> Result<()> {
    if !web_ui && actor.is_some() {
        return crate::settings::refuse("Browser enrollment requires the web UI");
    }
    serve_mode(settings, policy, actor, false, web_ui).await
}

pub async fn serve_fresh_local(settings: Settings, policy: crate::core::Policy) -> Result<()> {
    serve_mode(settings, policy, None, true, true).await
}

async fn serve_mode(
    settings: Settings,
    policy: crate::core::Policy,
    actor: Option<String>,
    fresh_local: bool,
    web_ui: bool,
) -> Result<()> {
    use std::io::IsTerminal;
    if actor.is_some() && (!std::io::stdin().is_terminal() || !std::io::stdout().is_terminal()) {
        anyhow::bail!("Browser owner enrollment requires an interactive foreground terminal");
    }
    let (host, port) = (settings.server.host, settings.server.port);
    if fresh_local {
        anyhow::ensure!(
            host == std::net::Ipv4Addr::LOCALHOST
                && settings.server.tls.is_none()
                && !settings.server.mcp_http,
            "Fresh browser setup requires a direct private Forge loopback listener."
        );
    }
    if !host.is_loopback() {
        return crate::settings::refuse(format!(
            "server host {host} is not a loopback address: Forge serves only 127.0.0.0/8 or ::1"
        ));
    }
    let tls = settings
        .server
        .tls
        .as_ref()
        .map(crate::tls::acceptor)
        .transpose()?;
    let home = settings.paths.home.clone();
    let config = settings.runtime_config(&policy)?;
    let resolved = settings.clone();
    settings.install();
    settings.paths.ensure_dirs()?;
    let origin = std::env::var("SOULSTEADS_FORGE_HTTPS_ORIGIN").unwrap_or_default();
    let managed = crate::managed::Managed::load(&home, &origin, None)?;
    anyhow::ensure!(
        origin.is_empty() || managed.is_some(),
        "Missing private Manager profile"
    );
    anyhow::ensure!(
        managed.is_none() || (web_ui && !fresh_local && actor.is_none()),
        "Manager sign-in requires a configured web dashboard without local enrollment"
    );
    // Serialize recording a new workflow layout with an initial portable
    // queue restore. The startup policy may have been loaded before the edit.
    {
        let directory = crate::safety::directory(&home)?;
        rustix::fs::flock(
            &directory,
            rustix::fs::FlockOperation::NonBlockingLockShared,
        )
        .map_err(|_| {
            crate::settings::ConfigError(
                "Forge settings are being saved. Retry startup after the edit finishes.".into(),
            )
        })?;
        if !settings.paths.layout_marker().exists()
            && crate::core::load_policy(&home)?.dbos != policy.dbos
        {
            return crate::settings::refuse(
                "Saved queue settings changed during startup. Start Forge again to load them.",
            );
        }
        settings.paths.check_layout()?;
    }
    let address = SocketAddr::new(host, port);
    let listener = tokio::net::TcpListener::bind(address).await.map_err(|error| {
        let advice = match error.kind() {
            std::io::ErrorKind::AddrInUse => "That address is already in use. Choose another --port or stop the existing listener.",
            std::io::ErrorKind::AddrNotAvailable => "That loopback address is unavailable. Check the configured --host.",
            std::io::ErrorKind::PermissionDenied => "The service account cannot open that port. Choose another --port.",
            _ => "Check the configured loopback host and port.",
        };
        crate::settings::ConfigError(format!("Forge could not listen on {address}. {advice}"))
    })?;
    let mut runtime = crate::dbos::Runtime::new(&settings.paths, config.clone())?;
    // Runtime retains the exclusive home owner lock across lifecycle recovery,
    // describe and later close, so these fixed lifecycle identities are never
    // used concurrently within one home.
    crate::plugin::reconcile_lifecycle(&home)?;
    let store = Arc::new(crate::dbos::admission::AdmissionStore::initialize(
        &settings.paths,
        &policy.home_id,
    )?);
    let plugins = crate::plugin::load(&home, &policy.plugins).await?;
    let core = Core::new(
        settings.paths.clone(),
        policy,
        config.clone(),
        store.clone(),
        plugins,
    )?;
    let enrollment_code = actor
        .as_deref()
        .map(|actor| core.browser_owner.issue(&core.store, &core.policy, actor))
        .transpose()?;
    let _ = core.settings.set(resolved);
    // Before any DBOS recovery can run: terminate orphaned plugin and harness trees
    // from a previous process without retrying their unresolved effect intents.
    core.reconcile_plugin_effects()?;
    core.reconcile_harness_attempts()?;
    runtime.application = Some(core.clone());
    let c = core.clone();
    runtime.register_workflow(crate::core::WORKFLOW, move |input| {
        crate::workflows::execute(c.clone(), input)
    })?;
    let c = core.clone();
    runtime.register_workflow(crate::core::SCHEDULED, move |input| {
        crate::workflows::scheduled(c.clone(), input)
    })?;
    let bridge = runtime.install_submission_bridge(store)?;
    core.bridge
        .set(bridge)
        .map_err(|_| anyhow::anyhow!("bridge initialized twice"))?;
    // Native migrations/queues precede client connection and all recovery.
    runtime.prepare().await?;
    core.client
        .set(config.connect_client().await?)
        .map_err(|_| anyhow::anyhow!("client initialized twice"))?;
    // Prepare accepts only the exact authorized pending and previous native
    // definitions. Reconcile the chosen revision before launching the scheduler.
    for name in core.heal_schedule_edits().await? {
        eprintln!(
            "pending schedule edit {name:?} could not be reconciled; retained for operator inspection"
        );
    }
    // Admissions without a native workflow (a restored or damaged database) become
    // RECOVERY_REQUIRED; native workflows without an admission are reported. Neither
    // is replayed or run blindly.
    let consistency = core.check_consistency().await?;
    for (key, what) in [
        (
            "lost",
            "admitted runs without a native workflow (RECOVERY_REQUIRED; reconcile them)",
        ),
        (
            "orphans",
            "native workflows without a Forge admission (reported, not run by Forge)",
        ),
    ] {
        if let Some(n) = consistency[key].as_array().filter(|a| !a.is_empty()) {
            eprintln!("consistency: {} {what}", n.len());
        }
    }
    // Installed plugins are loaded (and unfinished installs removed) before DBOS
    // recovery can re-enter a run that uses one.
    core.plugins_startup().await?;
    runtime.launch().await?;
    // A decision recorded just before a crash may not have woken its waiting run.
    core.approvals_redeliver().await?;
    if let Some(code) = enrollment_code {
        println!("Browser owner enrollment code (expires after 15 minutes; one use): {code}");
        println!(
            "Open the Forge dashboard and create your account. Existing actor credentials are unchanged."
        );
    }
    if fresh_local {
        let (registration, launcher) =
            LocalRegistration::publish(&core, listener.local_addr()?.port())?;
        if core.local_registration.set(registration).is_err() {
            anyhow::bail!("Forge local registration was already initialized.");
        }
        eprintln!(
            "Open the private Forge setup launcher at {}",
            launcher.display()
        );
        local_setup::open_browser(&launcher);
    }
    let desktop_port = (host == std::net::Ipv4Addr::LOCALHOST && tls.is_none())
        .then(|| listener.local_addr().map(|address| address.port()))
        .transpose()?;
    let app = router_with_ui(core.clone(), desktop_port, web_ui);
    let app = match managed {
        Some(client) => crate::manager_access::attach(app, client, core.clone()),
        None => app,
    };
    let shutdown = async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal registration");
        tokio::select! {_=tokio::signal::ctrl_c()=>{},_=term.recv()=>{}}
    };
    let result = if let Some(acceptor) = tls {
        axum::serve(crate::tls::Listener::new(listener, acceptor), app)
            .with_graceful_shutdown(shutdown)
            .await
    } else {
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown)
            .await
    };
    runtime.shutdown().await;
    let close = crate::plugin::close(&core.home, &core.plugins).await;
    if let Some(client) = core.client.get() {
        client.close().await;
    }
    close?;
    result?;
    Ok(())
}
