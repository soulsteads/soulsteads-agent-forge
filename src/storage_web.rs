//! Browser-only, configure-authorized settings storage for the Forge dashboard.
use crate::{
    browser_sessions::SessionKey,
    config_reviews::ReviewError,
    config_store::{Error, Intent},
    core::Core,
    server::session_key,
    settings_storage,
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

pub(crate) struct Pending {
    confirmation: String,
    intent: Intent,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ticket {
    ticket: Uuid,
}

fn problem(status: StatusCode, error: impl ToString) -> Response {
    (status, Json(json!({"error": error.to_string()}))).into_response()
}

fn outcome(error: Error) -> Response {
    let status = match error {
        Error::Invalid => StatusCode::BAD_REQUEST,
        Error::Conflict | Error::Incompatible => StatusCode::CONFLICT,
        Error::Unsafe => StatusCode::FORBIDDEN,
        Error::Unavailable | Error::Unconfirmed => StatusCode::SERVICE_UNAVAILABLE,
    };
    problem(status, error)
}

fn review_error(error: ReviewError) -> Response {
    let status = match error {
        ReviewError::Busy => StatusCode::TOO_MANY_REQUESTS,
        ReviewError::Expired => StatusCode::CONFLICT,
        ReviewError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    problem(status, error)
}

fn unauthorized() -> Response {
    problem(
        StatusCode::UNAUTHORIZED,
        "Sign in to manage Forge settings storage.",
    )
}

fn authority_error(status: StatusCode) -> Response {
    if status == StatusCode::UNAUTHORIZED {
        unauthorized()
    } else {
        problem(
            status,
            "Settings storage requires the configure capability.",
        )
    }
}

fn storage_error(error: settings_storage::Error) -> Response {
    match error {
        settings_storage::Error::Store(error) => outcome(error),
        settings_storage::Error::EstablishedQueues => problem(StatusCode::CONFLICT, error),
    }
}

fn authorize(core: &Core, headers: &HeaderMap) -> Result<(SessionKey, String), StatusCode> {
    let key = session_key(headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let actor = core
        .browser_sessions
        .actor(key)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    core.permit(&actor, "configure", None)
        .map_err(|_| StatusCode::FORBIDDEN)?;
    Ok((key, actor))
}

pub(crate) async fn status(State(core): State<Arc<Core>>, headers: HeaderMap) -> Response {
    if let Err(status) = authorize(&core, &headers) {
        return authority_error(status);
    }
    match settings_storage::status(&core.home).await {
        Ok(status) => Json(status).into_response(),
        Err(error) => outcome(error),
    }
}

pub(crate) async fn preview(
    State(core): State<Arc<Core>>,
    headers: HeaderMap,
    body: Result<Json<Intent>, JsonRejection>,
) -> Response {
    let (session, actor) = match authorize(&core, &headers) {
        Ok(auth) => auth,
        Err(status) => return authority_error(status),
    };
    let Ok(Json(intent)) = body else {
        return outcome(Error::Invalid);
    };
    let Ok(_worker) = core.storage_worker.try_acquire() else {
        return outcome(Error::Conflict);
    };
    let plan = match settings_storage::preview(&core.home, &intent).await {
        Ok(plan) => plan,
        Err(error) => return storage_error(error),
    };
    let public_review = plan.browser_review();
    let pending = Pending {
        confirmation: plan.confirmation,
        intent,
    };
    let ticket = match core.storage_reviews.issue(session, pending) {
        Ok(ticket) => ticket,
        Err(error) => return review_error(error),
    };
    // A sign-out that raced the preview must not leave a credential in a review.
    if core.browser_sessions.actor(session).as_deref() != Some(actor.as_str()) {
        let _ = core.storage_reviews.revoke(&session);
        return unauthorized();
    }
    Json(json!({"ticket": ticket, "plan": public_review})).into_response()
}

pub(crate) async fn apply(
    State(core): State<Arc<Core>>,
    headers: HeaderMap,
    body: Result<Json<Ticket>, JsonRejection>,
) -> Response {
    let (session, actor) = match authorize(&core, &headers) {
        Ok(auth) => auth,
        Err(status) => return authority_error(status),
    };
    let Ok(Json(Ticket { ticket })) = body else {
        return outcome(Error::Invalid);
    };
    let Ok(_worker) = core.storage_worker.try_acquire() else {
        return outcome(Error::Conflict);
    };
    let pending = match core.storage_reviews.take(&session, ticket) {
        Ok(pending) => pending,
        Err(error) => return review_error(error),
    };
    let authorized = || {
        core.browser_sessions.actor(session).as_deref() == Some(actor.as_str())
            && core.permit(&actor, "configure", None).is_ok()
    };
    match settings_storage::apply(
        &core.home,
        &pending.intent,
        &pending.confirmation,
        authorized,
    )
    .await
    {
        Ok(status) => match core.record(
            &actor,
            "settings_storage",
            "config.json",
            "reviewed settings saved",
        ) {
            Ok(()) => Json(status).into_response(),
            Err(_) => outcome(Error::Unconfirmed),
        },
        Err(error) => storage_error(error),
    }
}

pub(crate) async fn cancel(
    State(core): State<Arc<Core>>,
    headers: HeaderMap,
    body: Result<Json<Ticket>, JsonRejection>,
) -> Response {
    let (session, _) = match authorize(&core, &headers) {
        Ok(auth) => auth,
        Err(status) => return authority_error(status),
    };
    let Ok(Json(Ticket { ticket })) = body else {
        return outcome(Error::Invalid);
    };
    match core.storage_reviews.take(&session, ticket) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => review_error(error),
    }
}
