// Manager web client shared by the Soulsteads dashboards. Each service
// retains its own account policy. No credential is shared between products.
use axum::{
    http::{header, HeaderMap, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Redirect, Response},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
use uuid::Uuid;

pub const START: &str = "/auth/manager/start";
pub const CALLBACK: &str = "/auth/manager/callback";
const SESSION: &str = "__Host-soulsteads-product";
const FLOW: &str = "__Host-soulsteads-login";
const UNAVAILABLE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const DENIED: StatusCode = StatusCode::UNAUTHORIZED;
pub type Result<T> = std::result::Result<T, StatusCode>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    manager_origin: String,
    product_origin: String,
    issuer: String,
    client_id: String,
    client_secret: String,
    team: String,
    ca_pem: Option<String>,
    principals: Vec<Principal>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Principal {
    subject: Uuid,
    role: Option<String>,
    account: String,
}
struct Flow {
    expires: Instant,
    state: String,
    verifier: String,
}
pub struct Grant {
    pub account: String,
    subject: (Uuid, Option<String>),
    token: String,
    expires: Instant,
}
#[derive(Clone)]
struct Session {
    handle: String,
    subject: (Uuid, Option<String>),
    token: String,
    expires: Instant,
}
pub struct Managed {
    cfg: Config,
    client: reqwest::Client,
    flows: Mutex<HashMap<String, Flow>>,
    sessions: Mutex<HashMap<String, Session>>,
    requests: tokio::sync::Semaphore,
}

fn random() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str> {
    let mut found = None;
    for header in headers.get_all(header::COOKIE) {
        for pair in header.to_str().map_err(|_| DENIED)?.split(';') {
            if let Some((_, value)) = pair.trim().split_once('=').filter(|(key, _)| *key == name) {
                if found.is_some()
                    || value.len() != 64
                    || !value.bytes().all(|c| c.is_ascii_hexdigit())
                {
                    return Err(DENIED);
                }
                found = Some(value);
            }
        }
    }
    found.ok_or(DENIED)
}
fn set_cookie(response: &mut Response, name: &str, value: &str, age: u64) {
    let mut header = HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={age}"
    ))
    .expect("generated cookie");
    header.set_sensitive(true);
    response.headers_mut().append(header::SET_COOKIE, header);
}
fn origin(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (url.scheme() == "https" && url.origin().ascii_serialization() == value && !value.contains('*'))
        .then_some(url)
}
fn name(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}
fn invalid() -> io::Error {
    io::Error::other("Invalid or missing private manager-auth.json, origin or principal mapping")
}
impl Managed {
    /// Validate the private profile and persist the cutover for live startup.
    /// Retained for products that do not need a separate readiness inspection.
    pub fn load(dir: &Path, local: &str, owner: Option<&str>) -> io::Result<Option<Self>> {
        let managed = Self::inspect(dir, local, owner)?;
        if let Some(client) = managed.as_ref() {
            client.persist_required(dir)?;
        }
        Ok(managed)
    }

    /// Validate without changing the product directory or contacting Manager.
    /// Call after verifying private ownership of the product directory and its
    /// ancestors. For a single-owner workspace pass its exact owner as `owner`.
    pub fn inspect(dir: &Path, local: &str, owner: Option<&str>) -> io::Result<Option<Self>> {
        let marker = dir.join("manager-auth.required");
        let file = match fs::File::options()
            .read(true)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
            )
            .open(dir.join("manager-auth.json"))
        {
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    && matches!(marker.symlink_metadata(),Err(e) if e.kind()==io::ErrorKind::NotFound) =>
            {
                return Ok(None);
            }
            other => other.map_err(|_| invalid())?,
        };
        let md = file.metadata()?;
        let uid = rustix::process::geteuid().as_raw();
        let parent = dir.symlink_metadata()?;
        if !parent.is_dir() || parent.uid() != uid || parent.mode() & 0o022 != 0 {
            return Err(invalid());
        }
        if !md.is_file()
            || md.nlink() != 1
            || md.uid() != uid
            || md.mode() & 0o077 != 0
            || md.len() > 262144
        {
            return Err(invalid());
        }
        let cfg: Config = serde_json::from_reader(file.take(262145)).map_err(|_| invalid())?;
        let mut subjects = HashSet::new();
        let mut accounts = HashSet::new();
        if cfg.product_origin != local
            || origin(local).ok_or_else(invalid)?.host()
                == origin(&cfg.manager_origin).ok_or_else(invalid)?.host()
            || !name(&cfg.client_id)
            || !name(&cfg.team)
            || !cfg.issuer.starts_with("manager.")
            || cfg.issuer == "manager."
            || !name(&cfg.issuer)
            || !(32..=512).contains(&cfg.client_secret.len())
            || !cfg
                .client_secret
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            || cfg.principals.is_empty()
            || cfg.principals.len() > 1000
            || !cfg.principals.iter().all(|p| {
                !p.subject.is_nil()
                    && p.role.as_ref().is_none_or(|r| name(r))
                    && subjects.insert((p.subject, &p.role))
                    && accounts.insert(&p.account)
                    && owner.map_or_else(|| name(&p.account), |o| o == p.account)
            })
        {
            return Err(invalid());
        }
        let mut client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5));
        if let Some(pem) = &cfg.ca_pem {
            client = client.tls_built_in_root_certs(false).add_root_certificate(
                reqwest::Certificate::from_pem(pem.as_bytes()).map_err(|_| invalid())?,
            );
        }
        let client = client.build().map_err(|_| invalid())?;
        match marker.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            _ => return Err(invalid()),
        }
        Ok(Some(Self {
            cfg,
            client,
            flows: Mutex::default(),
            sessions: Mutex::default(),
            requests: tokio::sync::Semaphore::new(32),
        }))
    }

    /// Persist a live startup’s cutover even if the secret later disappears.
    pub fn persist_required(&self, dir: &Path) -> io::Result<()> {
        let marker = dir.join("manager-auth.required");
        match fs::OpenOptions::new()
            .create_new(true)
            .mode(0o600)
            .write(true)
            .open(&marker)
        {
            Ok(file) => file.sync_all()?,
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    && marker.symlink_metadata()?.is_file() =>
            {
                ()
            }
            Err(_) => return Err(invalid()),
        }
        Ok(())
    }

    pub fn valid_request(&self, headers: &HeaderMap, uri: &Uri, write: bool) -> bool {
        let mut hosts = headers.get_all(header::HOST).iter();
        let mut origins = headers.get_all(header::ORIGIN).iter();
        uri.authority().is_none()
            && hosts
                .next()
                .is_some_and(|h| h == &self.cfg.product_origin[8..])
            && hosts.next().is_none()
            && origins
                .next()
                .map_or(!write, |o| o == self.cfg.product_origin.as_str())
            && origins.next().is_none()
    }
    fn callback(&self) -> String {
        format!("{}{CALLBACK}", self.cfg.product_origin)
    }
    pub fn start(&self) -> Result<Response> {
        let id = random();
        let state = random();
        let verifier = random();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse(&self.cfg.manager_origin).map_err(|_| UNAVAILABLE)?;
        url.set_path("/team");
        url.query_pairs_mut().extend_pairs([
            ("client_id", self.cfg.client_id.as_str()),
            ("redirect_uri", &self.callback()),
            ("response_type", "code"),
            ("state", &state),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ]);
        let now = Instant::now();
        let mut flows = self.flows.lock().map_err(|_| UNAVAILABLE)?;
        flows.retain(|_, f| f.expires > now);
        if flows.len() >= 256 {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        flows.insert(
            id.clone(),
            Flow {
                expires: now + Duration::from_secs(300),
                state,
                verifier,
            },
        );
        let mut response = Redirect::to(url.as_str()).into_response();
        set_cookie(&mut response, FLOW, &id, 300);
        Ok(response)
    }
    async fn post<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        fields: &[(&str, &str)],
    ) -> Result<T> {
        let _slot = self.requests.try_acquire().map_err(|_| UNAVAILABLE)?;
        let mut form = vec![
            ("client_id", self.cfg.client_id.as_str()),
            ("client_secret", self.cfg.client_secret.as_str()),
        ];
        form.extend_from_slice(fields);
        let mut res = self
            .client
            .post(format!("{}/api/identity/{path}", self.cfg.manager_origin))
            .form(&form)
            .send()
            .await
            .map_err(|_| UNAVAILABLE)?;
        if res.status() != StatusCode::OK {
            return Err(if res.status().is_client_error() {
                DENIED
            } else {
                UNAVAILABLE
            });
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| UNAVAILABLE)? {
            if bytes.len() + chunk.len() > 16384 {
                return Err(UNAVAILABLE);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)
    }
    /// Check an identity already authenticated by the workload listener.
    /// This backchannel uses the application credential, never a browser token.
    #[allow(dead_code)]
    pub async fn workload_routes(
        &self,
        agent: &str,
        fingerprint: &str,
    ) -> Result<(String, Vec<String>)> {
        #[derive(Deserialize)]
        struct Reply {
            id: Uuid,
            iss: String,
            aud: String,
            team: String,
            agent: String,
            fingerprint: String,
            routes: Vec<String>,
        }
        let reply: Reply = self
            .post(
                "workload",
                &[("agent", agent), ("fingerprint", fingerprint)],
            )
            .await?;
        if reply.id.is_nil()
            || reply.iss != self.cfg.issuer
            || reply.aud != self.cfg.client_id
            || reply.team != self.cfg.team
            || reply.agent != agent
            || reply.fingerprint != fingerprint
            || reply.routes.is_empty()
            || reply.routes.len() > 128
            || !reply.routes.iter().all(|r| name(r))
        {
            return Err(DENIED);
        }
        Ok((reply.id.to_string(), reply.routes))
    }
    async fn resolve(&self, token: &str) -> Result<(Uuid, Option<String>)> {
        #[derive(Deserialize)]
        struct Check {
            active: bool,
            iss: Option<String>,
            aud: Option<String>,
            team: Option<String>,
            sub: Option<Uuid>,
            product_role: Option<String>,
            exp: Option<u64>,
        }
        let mut fields = vec![("token", token)];
        if self.cfg.principals.iter().any(|p| p.role.is_some()) {
            fields.push(("role_protocol", "1"));
        }
        let c: Check = self.post("introspect", &fields).await?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| UNAVAILABLE)?
            .as_secs();
        if !c.active
            || c.iss.as_ref() != Some(&self.cfg.issuer)
            || c.aud.as_ref() != Some(&self.cfg.client_id)
            || c.team.as_ref() != Some(&self.cfg.team)
            || c.exp.is_none_or(|t| t <= now)
        {
            return Err(DENIED);
        }
        Ok((c.sub.ok_or(DENIED)?, c.product_role))
    }
    pub async fn finish(&self, headers: &HeaderMap, uri: &Uri) -> Result<Grant> {
        #[derive(Deserialize)]
        struct Exchange {
            access_token: String,
            token_type: String,
            expires_in: u64,
        }
        let key = cookie(headers, FLOW)?;
        let flow = self
            .flows
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .remove(key)
            .ok_or(DENIED)?;
        let mut code = None;
        let mut state = None;
        for (k, v) in url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes()) {
            match k.as_ref() {
                "state" if state.is_none() => state = Some(v),
                "code" if code.is_none() => code = Some(v),
                _ => return Err(DENIED),
            }
        }
        let code = code
            .filter(|c| c.len() == 64 && c.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(DENIED)?;
        if flow.expires <= Instant::now() || state.as_deref() != Some(&flow.state) {
            return Err(DENIED);
        }
        let issued = Instant::now();
        let exchange: Exchange = self
            .post(
                "token",
                &[
                    ("code", &code),
                    ("grant_type", "authorization_code"),
                    ("redirect_uri", &self.callback()),
                    ("code_verifier", &flow.verifier),
                ],
            )
            .await?;
        if exchange.token_type != "Bearer"
            || !(1..=900).contains(&exchange.expires_in)
            || exchange.access_token.len() != 64
        {
            return Err(DENIED);
        }
        let token = exchange.access_token;
        let subject = self.resolve(&token).await?;
        let Some(p) = self
            .cfg
            .principals
            .iter()
            .find(|p| p.subject == subject.0 && p.role == subject.1)
        else {
            self.revoke(&token).await;
            return Err(StatusCode::FORBIDDEN);
        };
        Ok(Grant {
            subject,
            token,
            account: p.account.clone(),
            expires: issued + Duration::from_secs(exchange.expires_in),
        })
    }
    pub fn accept(&self, grant: Grant, handle: String, mut response: Response) -> Result<Response> {
        let mut sessions = self.sessions.lock().map_err(|_| UNAVAILABLE)?;
        let now = Instant::now();
        sessions.retain(|_, s| s.expires > now);
        if sessions.len() >= 1024 || grant.expires <= now {
            return Err(UNAVAILABLE);
        }
        let key = random();
        sessions.insert(
            key.clone(),
            Session {
                handle,
                subject: grant.subject,
                token: grant.token,
                expires: grant.expires,
            },
        );
        set_cookie(&mut response, FLOW, "", 0);
        set_cookie(&mut response, SESSION, &key, 900);
        Ok(response)
    }
    /// Return an existing handle solely to end a local session during an outage.
    /// This is never an authorization check.
    pub fn logout_handle(&self, headers: &HeaderMap) -> Result<String> {
        let key = cookie(headers, SESSION)?;
        self.sessions
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .get(key)
            .map(|s| s.handle.clone())
            .ok_or(DENIED)
    }

    /// Check the live grant at the pinned Manager for each protected operation.
    pub async fn admit(&self, headers: &HeaderMap) -> Result<String> {
        let key = cookie(headers, SESSION)?;
        let session = self
            .sessions
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .get(key)
            .cloned()
            .ok_or(DENIED)?;
        if session.expires <= Instant::now()
            || self.resolve(&session.token).await? != session.subject
            || self.logout_handle(headers)? != session.handle
        {
            return Err(DENIED);
        }
        Ok(session.handle)
    }
    async fn revoke(&self, token: &str) {
        let _ = self
            .post::<serde_json::Value>("revoke", &[("token", token)])
            .await;
    }
    pub async fn logout(&self, headers: &HeaderMap) {
        if let Ok(key) = cookie(headers, SESSION) {
            let session = self.sessions.lock().ok().and_then(|mut s| s.remove(key));
            if let Some(s) = session {
                self.revoke(&s.token).await;
            }
        }
    }
}

/// Shared browser admission for products that already have a session store.
/// The caller chooses permitted routes and supplies a local account lookup.
/// Only the product sees the returned handle. An early response is final.
impl Managed {
    pub async fn enter(
        &self,
        headers: &HeaderMap,
        uri: &Uri,
        method: &axum::http::Method,
        home: &'static str,
        logout: bool,
        issue: impl FnOnce(&str) -> Result<String>,
    ) -> std::result::Result<String, Response> {
        use axum::http::Method;
        let get = method == Method::GET;
        let path = uri.path();
        if !self.valid_request(headers, uri, !matches!(*method, Method::GET | Method::HEAD))
            || headers.contains_key("x-soulsteads-desktop")
        {
            return Err(StatusCode::FORBIDDEN.into_response());
        }
        if get && path == START && uri.query().is_none() {
            return Err(self.start().into_response());
        }
        if get && path == CALLBACK {
            let grant = self.finish(headers, uri).await.map_err(|s| {
                (
                    s,
                    "Manager sign-in failed. Return to the product to try again.",
                )
                    .into_response()
            })?;
            let handle = match issue(&grant.account) {
                Ok(value) => value,
                Err(status) => {
                    self.revoke(&grant.token).await;
                    return Err(status.into_response());
                }
            };
            self.logout(headers).await;
            return Err(self
                .accept(grant, handle, Redirect::to(home).into_response())
                .into_response());
        }
        if logout {
            return self
                .logout_handle(headers)
                .map_err(IntoResponse::into_response);
        }
        match self.admit(headers).await{
            Ok(handle)=>Ok(handle),
            Err(StatusCode::UNAUTHORIZED) if get && (path==home || path=="/")=>{
                Err(axum::response::Html(r#"<!doctype html><html lang="en"><head><meta name="viewport" content="width=device-width,initial-scale=1"><title>Sign in · Soulsteads</title></head><body><main><h1>Soulsteads</h1><p>This installation uses Agent Manager for sign-in.</p><a href="/auth/manager/start">Sign in with Agent Manager</a></main></body></html>"#).into_response())
            }
            Err(status)=>Err(status.into_response()),
        }
    }
}

/// Apply to responses produced before a product's normal response middleware.
pub fn private_response(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
    );
    response
}
