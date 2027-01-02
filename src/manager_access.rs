//! The Manager web grant identifies a configured Forge actor. Workflows still
//! require that actor's existing capabilities and object ownership.
use crate::{
    browser_sessions::SessionKey,
    core::Core,
    managed::{Managed, private_response},
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use futures::StreamExt;
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[derive(Clone)]
struct Access(Arc<Managed>, Arc<Core>);

pub(crate) fn attach(router: Router, client: Managed, core: Arc<Core>) -> Router {
    router.layer(middleware::from_fn_with_state(
        Access(Arc::new(client), core),
        gate,
    ))
}

#[derive(Clone)]
pub(crate) struct Proof(Arc<Managed>, HeaderMap);
impl Proof {
    pub(crate) async fn authorized(&self) -> bool {
        self.0.admit(&self.1).await.is_ok()
    }
}

fn retire(core: &Core, token: &str) -> crate::managed::Result<()> {
    let key = SessionKey::parse(token).ok_or(StatusCode::UNAUTHORIZED)?;
    core.browser_sessions
        .revoke(key)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    core.storage_reviews
        .revoke(&key)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

async fn gate(
    State(Access(client, core)): State<Access>,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let method = request.method();
    let headers = request.headers();
    let browser = headers.contains_key(header::ORIGIN)
        || headers.contains_key("sec-fetch-site")
        || headers.contains_key(header::COOKIE);
    // Keep the separately authenticated CLI, machine hooks, MCP and plugin
    // transports intact. A browser session never gains their capabilities.
    let service = (matches!(path, "/api" | "/api/stream") || path.starts_with("/api/plugins/"))
        && headers
            .get(header::AUTHORIZATION)
            .is_some_and(|v| v.as_bytes().starts_with(b"Bearer "));
    if service || path.starts_with("/hooks/") || path.starts_with("/mcp") {
        return if browser {
            StatusCode::FORBIDDEN.into_response()
        } else {
            next.run(request).await
        };
    }
    let status = path == "/api/browser/account" && method == Method::GET;
    let logout = path == "/api/browser/session" && method == Method::DELETE;
    if (path.starts_with("/api/browser/") && !(status || logout)) || path == "/setup/open" {
        return StatusCode::FORBIDDEN.into_response();
    }
    let token = match client
        .enter(headers, request.uri(), method, "/", logout, |name| {
            if !core.policy.actors.contains_key(name) {
                return Err(StatusCode::FORBIDDEN);
            }
            if let Ok(previous) = client.logout_handle(headers) {
                retire(&core, &previous)?;
            }
            core.browser_sessions
                .issue_managed(name)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
                .ok_or(StatusCode::TOO_MANY_REQUESTS)
        })
        .await
    {
        Ok(token) => token,
        Err(reply) => {
            if reply.status() == StatusCode::UNAUTHORIZED
                && !matches!(path, crate::managed::START | crate::managed::CALLBACK)
                && let Ok(previous) = client.logout_handle(headers)
            {
                let _ = retire(&core, &previous);
                client.logout(headers).await;
            }
            return private_response(reply);
        }
    };
    let binding = format!("manager.{:x}", Sha256::digest(token.as_bytes()));
    if status {
        return private_response(
            Json(serde_json::json!({"mode":"manager","binding":binding})).into_response(),
        );
    }
    if !matches!(path, "/api" | "/api/stream")
        && !path.starts_with("/api/settings/")
        && !path.starts_with("/api/plugins/")
        && !logout
    {
        if !matches!(*method, Method::GET | Method::HEAD)
            || headers.contains_key(header::AUTHORIZATION)
        {
            return StatusCode::FORBIDDEN.into_response();
        }
        return next.run(request).await;
    }
    if headers.get_all(header::AUTHORIZATION).iter().count() != 1
        || !headers
            .get(header::AUTHORIZATION)
            .is_some_and(|v| v == format!("ForgeSession {binding}").as_str())
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let stream = path == "/api/stream";
    let proof = Proof(client.clone(), headers.clone());
    request.extensions_mut().insert(proof.clone());
    request.headers_mut().remove(header::COOKIE);
    let mut value =
        HeaderValue::from_str(&format!("ForgeSession {token}")).expect("generated browser session");
    value.set_sensitive(true);
    request.headers_mut().insert(header::AUTHORIZATION, value);
    let reply = next.run(request).await;
    if logout {
        client.logout(&proof.1).await;
    }
    if stream && reply.status().is_success() {
        let (parts, body) = reply.into_parts();
        let checked = body.into_data_stream().take_while(move |_| {
            let proof = proof.clone();
            async move { proof.authorized().await }
        });
        return Response::from_parts(parts, axum::body::Body::from_stream(checked));
    }
    reply
}
