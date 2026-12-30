//! HTTP-level tests of the dashboard's security posture and the authenticated stream.
use crate::{
    core::{self, Core, hash},
    dbos::admission::{AdmissionStore, Envelope, Invocation},
    settings::Paths,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

fn core() -> (tempfile::TempDir, Arc<Core>) {
    let home = tempfile::tempdir().unwrap();
    core::init(home.path()).unwrap();
    let mut policy = core::load_policy(home.path()).unwrap();
    policy.actors.insert(
        "stranger".into(),
        core::Actor {
            token: "s".repeat(32),
            capabilities: vec!["read".into(), "execute".into()],
            types: vec![],
        },
    );
    let config = crate::settings::Settings::for_tests(&policy)
        .runtime_config(&policy)
        .unwrap();
    let store = Arc::new(
        AdmissionStore::initialize(&Paths::defaults(home.path()), &policy.home_id).unwrap(),
    );
    let core = Core::new(
        Paths::defaults(home.path()),
        policy,
        config,
        store,
        BTreeMap::new(),
    )
    .unwrap();
    (home, core)
}
fn admit(core: &Core, key: &str) -> Envelope {
    let definition = json!({"type":"echo","input":{"text":"x"}});
    core.register("operator", "w", definition.clone()).ok();
    let invocation = Invocation::from_json(&json!({"format_version":1,"home_id":core.policy.home_id,"scope":"operator","workflow_name":core::WORKFLOW,"request_id":key,"workflow_version":core::VERSION,"principal":"operator","workspace":"w","plugin":"echo","resource":"bounded-work-queue","policy_ref":"configured-actor","definition_sha256":hash(crate::canonical::to_vec(&definition).unwrap()),"action_sha256":core.action_hash("operator",&definition).unwrap(),"parameters":{},"evidence":[],"authorization_expires_at_ms":null}).to_string()).unwrap();
    core.store.admit(&invocation).unwrap().envelope
}
async fn serve(core: Arc<Core>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, crate::server::router(core))
            .await
            .unwrap();
    });
    format!("http://{address}")
}

#[tokio::test]
async fn every_core_response_carries_the_restrictive_security_headers() {
    let (_home, core) = core();
    let base = serve(core).await;
    let client = reqwest::Client::new();
    for (path, post) in [
        ("/", false),
        ("/assets/forge-ui.js", false),
        ("/assets/forge-core.js", false),
        ("/assets/forge-ui.css", false),
        ("/assets/forge-base.css", false),
        ("/assets/favicon.svg", false),
        ("/assets/missing.js", false),
        ("/api", true),
    ] {
        let request = if post {
            client
                .post(format!("{base}{path}"))
                .json(&json!({"method":"snapshot"}))
        } else {
            client.get(format!("{base}{path}"))
        };
        let response = request.send().await.unwrap();
        let h = response.headers();
        assert_eq!(h["content-security-policy"], crate::server::CSP, "{path}");
        assert_eq!(h["x-content-type-options"], "nosniff", "{path}");
        assert_eq!(h["x-frame-options"], "DENY", "{path}");
        assert_eq!(h["referrer-policy"], "no-referrer", "{path}");
        assert!(
            h["cache-control"].to_str().unwrap().contains("no-store"),
            "{path}"
        );
        if path == "/assets/favicon.svg" {
            assert_eq!(response.status(), reqwest::StatusCode::OK);
            assert_eq!(h["content-type"], "image/svg+xml");
            assert!(
                response
                    .text()
                    .await
                    .unwrap()
                    .contains("<title>Agent Forge</title>")
            );
        }
    }
    let csp = crate::server::CSP;
    for needed in [
        "default-src 'none'",
        "script-src 'self'",
        "style-src 'self'",
        "frame-ancestors 'none'",
        "base-uri 'none'",
        "connect-src 'self'",
    ] {
        assert!(csp.contains(needed), "{needed}");
    }
    assert!(!csp.contains("unsafe-inline") && !csp.contains("unsafe-eval"));
}

#[test]
fn the_dashboard_is_compatible_with_the_policy_and_renders_data_safely() {
    let page = include_str!("../assets/dashboard.html");
    assert!(page.contains(r#"rel="icon" type="image/svg+xml" href="/assets/favicon.svg""#));
    // No inline script or style, and no inline event handler or style attribute.
    assert!(!page.contains("<style"));
    for script in page.split("<script").skip(1) {
        let tag = script.split('>').next().unwrap();
        assert!(tag.contains("src="), "inline script: {tag}");
    }
    for forbidden in [
        " onclick=",
        " onload=",
        " onsubmit=",
        " style=",
        "javascript:",
    ] {
        assert!(!page.contains(forbidden), "{forbidden}");
    }
    // No script builds markup from data: rendering uses textContent and DOM nodes only.
    for (name, source) in [
        ("forge-core.js", include_str!("../assets/forge-core.js")),
        ("forge-ui.js", include_str!("../assets/forge-ui.js")),
        ("forge-views.js", include_str!("../assets/forge-views.js")),
    ] {
        for forbidden in [
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write",
            "eval(",
            "new Function",
            "localStorage",
            "sessionStorage",
        ] {
            assert!(!source.contains(forbidden), "{name} uses {forbidden}");
        }
        assert!(
            !source.contains("setAttribute(\"style\"") && !source.contains("setAttribute('style'"),
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_event_stream_authenticates_like_the_api_and_redacts_what_it_sends() {
    let (_home, core) = core();
    let e = admit(&core, "stream-run");
    let operator = core.policy.actors["operator"].token.clone();
    // A harness step with a retained ACP update log that contains the actor's token.
    let slot = "root/step:agent";
    core.store
        .write(|c| {
            c.execute(
                "INSERT INTO forge_flow_effects(run_id,slot,invocation_digest,action_digest,state,action) VALUES(?1,?2,'i','a','uncertain',?3)",
                rusqlite::params![e.dbos_id, slot, json!({"type":"harness","input":{"profile":"p"}}).to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let dir = core.harness_dir(&Core::harness_invocation(&e.dbos_id, slot, 1));
    std::fs::create_dir_all(&dir).unwrap();
    let lines = [
        json!({"ms":1,"kind":"agent_message_chunk","body":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":format!("secret {operator} text")}}}),
        json!({"ms":2,"kind":"permission","body":{"kind":"execute","decision":"denied","reason":"kind execute is denied by policy","locations":[]}}),
        json!({"ms":3,"kind":"tool_call","body":{"sessionUpdate":"tool_call","toolCallId":"t1","kind":"edit","status":"completed"}}),
    ];
    std::fs::write(
        dir.join("updates.jsonl"),
        lines
            .iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .unwrap();
    let base = serve(core.clone()).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/stream");
    let body = json!({"run_id":e.dbos_id});
    // No credential, a wrong one, a non-Bearer scheme, a token in the URL, another
    // actor, and an unknown run are all refused before any event is produced.
    for request in [
        client.post(&url).json(&body),
        client.post(&url).bearer_auth("x".repeat(32)).json(&body),
        client
            .post(&url)
            .header("authorization", format!("Basic {operator}"))
            .json(&body),
        client.post(format!("{url}?token={operator}")).json(&body),
        client.post(&url).bearer_auth("s".repeat(32)).json(&body),
        client
            .post(&url)
            .bearer_auth(&operator)
            .json(&json!({"run_id":"no-such-run"})),
    ] {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), 403);
        assert!(
            !response.headers()["content-type"]
                .to_str()
                .unwrap()
                .contains("event-stream")
        );
    }
    // The owner receives SSE: the state, the retained updates with stable ids, redacted.
    let mut response = client
        .post(&url)
        .bearer_auth(&operator)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert!(
        response.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    let mut seen = String::new();
    while !seen.contains("event: tool_call") {
        let chunk = tokio::time::timeout(std::time::Duration::from_secs(10), response.chunk())
            .await
            .expect("stream stalled")
            .unwrap()
            .expect("stream ended early");
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(!seen.contains(&operator), "token leaked into the stream");
    assert!(seen.contains("event: state") && !seen.contains("RECOVERY_REQUIRED"));
    assert!(seen.contains("id: root/step:agent#0") && seen.contains("event: permission"));
    assert!(seen.contains("\"decision\":\"denied\"") && seen.contains("[redacted]"));
    // Unknown fields are refused: the stream takes only a run id.
    let bad = client
        .post(&url)
        .bearer_auth(&operator)
        .json(&json!({"run_id":e.dbos_id,"actor":"x"}))
        .send()
        .await
        .unwrap();
    assert!(bad.status().is_client_error());
    // The paginated log read serves the same redacted evidence with a cursor.
    let page = core
        .run_logs(
            "operator",
            &e.dbos_id,
            Some("harness:root/step:agent"),
            Some(1),
            Some(1),
        )
        .await
        .unwrap();
    assert_eq!(
        (
            page["entries"][0]["type"].as_str(),
            page["next_after"].as_u64(),
            page["complete"].as_bool()
        ),
        (Some("permission"), Some(2), Some(false))
    );
    let index = core
        .run_logs("operator", &e.dbos_id, None, None, None)
        .await
        .unwrap();
    assert_eq!(index["sources"][1]["entries"], 3);
    assert!(
        core.run_logs("stranger", &e.dbos_id, None, None, None)
            .await
            .is_err()
    );
    assert!(
        core.run_logs("operator", &e.dbos_id, Some("harness:other"), None, None)
            .await
            .is_err()
    );
    assert!(!index.to_string().contains(&operator));
    let _: Value = index;
}

#[tokio::test]
async fn configuration_refusals_reach_the_client_as_bounded_messages_and_new_operations_are_closed()
{
    let (_home, core) = core();
    let operator = core.policy.actors["operator"].token.clone();
    let base = serve(core).await;
    let client = reqwest::Client::new();
    let call = |method: &str, params: Value| {
        client
            .post(format!("{base}/api"))
            .bearer_auth(&operator)
            .json(&json!({"method":method,"params":params}))
            .send()
    };
    let bad = call(
        "provider_set",
        json!({"kind":"model","name":"m","definition":{"base_url":"ftp://x/v1","model":"m"}}),
    )
    .await
    .unwrap();
    assert_eq!(bad.status(), 400);
    let body: Value = bad.json().await.unwrap();
    assert!(
        body["error"].as_str().unwrap().contains("model m refused"),
        "{body}"
    );
    let bad = call(
        "settings_set",
        json!({"key":"database.max_connections","value":1}),
    )
    .await
    .unwrap();
    assert_eq!(bad.status(), 400);
    assert!(
        bad.json::<Value>().await.unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("max_connections")
    );
    // Authority-forging and unknown parameters are refused for every new operation.
    for (method, params) in [
        (
            "approve",
            json!({"approval_id":"x","note":"n","actor":"root"}),
        ),
        ("run_logs", json!({"run_id":"x","path":"/etc/passwd"})),
        (
            "settings_set",
            json!({"key":"server.port","value":1,"home":"/"}),
        ),
        (
            "provider_remove",
            json!({"kind":"model","name":"x","force":true}),
        ),
        ("backup_start", json!({"destination":"/tmp/x"})),
    ] {
        let r = call(method, params).await.unwrap();
        assert_eq!(r.status(), 400, "{method}");
    }
    // Not logged in: every new operation requires the bearer credential.
    for method in [
        "overview",
        "agents",
        "approvals",
        "settings",
        "providers",
        "backups",
        "skills",
        "doctor",
        "runner_test",
        "definitions_export",
        "definitions_import",
        "service",
        "schedule_update",
        "schedules",
    ] {
        let r = client
            .post(format!("{base}/api"))
            .json(&json!({"method":method,"params":{}}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403, "{method}");
    }
    // Skills need no executor and are a real, read-only catalog.
    let skills: Value = call("skills", json!({}))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(skills["result"]["skills"][0]["name"], "forge-operations");
}

fn enable_mcp(core: &Core) {
    let mut settings = crate::settings::Settings::for_tests(&core.policy);
    settings.server.mcp_http = true;
    core.settings.set(settings).unwrap();
}

fn mcp_request(
    client: &reqwest::Client,
    base: &str,
    method: &str,
    params: Value,
) -> reqwest::RequestBuilder {
    client
        .post(format!("{base}/mcp"))
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2025-06-18")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
}

async fn exercise_mcp(client: &reqwest::Client, base: &str, core: &Core) {
    let initialize = || {
        mcp_request(
            client,
            base,
            "initialize",
            json!({
                "protocolVersion":"2025-06-18","capabilities":{},
                "clientInfo":{"name":"forge-test","version":"1"}
            }),
        )
    };
    let operator = &core.policy.actors["operator"].token;
    let reader = &core.policy.actors["stranger"].token;
    let unauthorized = initialize().send().await.unwrap();
    assert_eq!(unauthorized.status(), 401);
    assert_eq!(unauthorized.headers()["www-authenticate"], "Bearer");
    assert_eq!(
        initialize()
            .bearer_auth("invalid")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        initialize()
            .bearer_auth(reader)
            .header("origin", "https://example.invalid")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert!(
        !initialize()
            .bearer_auth(reader)
            .header("host", "example.invalid")
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let response = initialize().bearer_auth(reader).send().await.unwrap();
    assert_eq!(response.status(), 200);
    assert!(response.headers().get("mcp-session-id").is_none());
    assert!(response.json::<Value>().await.unwrap()["result"]["capabilities"]["tools"].is_object());

    let list = mcp_request(client, base, "tools/list", json!({}))
        .bearer_auth(reader)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(
        |tool| tool["name"] == "forge_register" && tool["annotations"]["readOnlyHint"] == false
    ));

    let register = || {
        mcp_request(
            client,
            base,
            "tools/call",
            json!({
                "name":"forge_register",
                "arguments":{"work_id":"via-mcp","definition":{"type":"echo","input":{"text":"hello"}}}
            }),
        )
    };
    let denied = register()
        .bearer_auth(reader)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(denied["result"]["isError"], true, "{denied}");
    assert!(core.work("operator", "via-mcp").is_err());
    let accepted = register()
        .bearer_auth(operator)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert!(
        !accepted["result"]["isError"].as_bool().unwrap_or(false),
        "{accepted}"
    );
    assert!(core.work("operator", "via-mcp").is_ok());
}

#[tokio::test]
async fn streamable_mcp_is_configurable_and_authorizes_each_request() {
    let (_home, core) = core();
    let client = reqwest::Client::new();
    let base = serve(core.clone()).await;
    assert_eq!(
        mcp_request(&client, &base, "tools/list", json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    enable_mcp(&core);
    let base = serve(core.clone()).await;
    exercise_mcp(&client, &base, &core).await;
}

#[tokio::test]
async fn streamable_mcp_over_https_uses_the_configured_certificate() {
    use std::os::unix::fs::PermissionsExt;

    let (_home, core) = core();
    enable_mcp(&core);
    let tls = tempfile::tempdir().unwrap();
    let certificate = tls.path().join("cert.pem");
    let private_key = tls.path().join("key.pem");
    let output = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:P-256",
            "-noenc",
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
            "-keyout",
        ])
        .arg(&private_key)
        .arg("-out")
        .arg(&certificate)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::set_permissions(&private_key, std::fs::Permissions::from_mode(0o600)).unwrap();
    let server_tls = crate::settings::TlsConfig {
        certificate: certificate.clone(),
        private_key,
    };
    let acceptor = crate::tls::acceptor(&server_tls).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("https://{}", listener.local_addr().unwrap());
    let app = crate::server::router(core.clone());
    tokio::spawn(async move {
        axum::serve(crate::tls::Listener::new(listener, acceptor), app)
            .await
            .unwrap();
    });
    let untrusted = reqwest::Client::new().get(&base).send().await;
    assert!(untrusted.is_err());
    let cert = reqwest::Certificate::from_pem(&std::fs::read(&certificate).unwrap()).unwrap();
    let client = reqwest::Client::builder()
        .tls_certs_merge([cert])
        .build()
        .unwrap();
    exercise_mcp(&client, &base, &core).await;
}

#[tokio::test]
async fn dashboard_sessions_keep_actor_scope_revoke_and_exclude_mcp() {
    let (_home, core) = core();
    enable_mcp(&core);
    let base = serve(core.clone()).await;
    let client = reqwest::Client::new();
    let login = || client.post(format!("{base}/api/browser/session"));
    let reader = &core.policy.actors["stranger"].token;
    assert_eq!(login().send().await.unwrap().status(), 401);
    assert_eq!(
        login()
            .bearer_auth("invalid")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let reply = login().bearer_auth(reader).send().await.unwrap();
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.headers()["cache-control"], "no-store");
    let body: Value = reply.json().await.unwrap();
    let session = body["session"].as_str().unwrap();
    assert_ne!(session, reader);
    assert_eq!(body["expires_in_seconds"], 3600);
    assert_eq!(body.as_object().unwrap().len(), 2);
    let auth = format!("ForgeSession {session}");
    let read = || {
        client
            .post(format!("{base}/api"))
            .json(&json!({"method":"skills","params":{}}))
    };
    assert_eq!(
        read()
            .header("authorization", &auth)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        read().bearer_auth(session).send().await.unwrap().status(),
        403
    );
    assert_eq!(
        login()
            .header("authorization", &auth)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let registration = json!({"method":"register","params":{"work_id":"browser-forbidden","definition":{"type":"echo","input":{"text":"fixture"}}}});
    assert_eq!(
        client
            .post(format!("{base}/api"))
            .header("authorization", &auth)
            .json(&registration)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert!(
        !core.policy.actors["stranger"]
            .capabilities
            .contains(&"register".to_owned())
    );
    assert_eq!(
        mcp_request(&client,&base,"initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"forge-test","version":"1"}}))
            .header("authorization", &auth).send().await.unwrap().status(),
        401
    );
    // A session cannot read a different actor's run stream.
    let existing = admit(&core, "browser-session-owned-run");
    assert_eq!(
        client
            .post(format!("{base}/api/stream"))
            .header("authorization", &auth)
            .json(&json!({"run_id":existing.dbos_id}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    // Only the explicit browser session is revoked. The configured actor bearer
    // remains valid across browser sign-out.
    assert_eq!(
        client
            .delete(format!("{base}/api/browser/session"))
            .header("authorization", &auth)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        read()
            .header("authorization", &auth)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        read().bearer_auth(reader).send().await.unwrap().status(),
        200
    );
    assert_eq!(
        client
            .delete(format!("{base}/api/browser/session"))
            .header("authorization", &auth)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        client
            .delete(format!("{base}/api/browser/session"))
            .bearer_auth(reader)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let next: Value = login()
        .bearer_auth(reader)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_ne!(next["session"], session);
    // A real stream opened by an owner session also closes after that session
    // is revoked. An already-admitted operation is not restarted or canceled.
    let operator = &core.policy.actors["operator"].token;
    let owner: Value = login()
        .bearer_auth(operator)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let owner_auth = format!("ForgeSession {}", owner["session"].as_str().unwrap());
    let mut stream = client
        .post(format!("{base}/api/stream"))
        .header("authorization", &owner_auth)
        .json(&json!({"run_id":existing.dbos_id}))
        .send()
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(5), stream.chunk())
            .await
            .unwrap()
            .unwrap()
            .is_some()
    );
    assert_eq!(
        client
            .delete(format!("{base}/api/browser/session"))
            .header("authorization", &owner_auth)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while stream.chunk().await.unwrap().is_some() {}
    })
    .await
    .expect("browser stream remained open after logout");
}

#[tokio::test]
async fn desktop_browser_session_requires_the_exact_cookie_and_window_binding() {
    let (_home, core) = core();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let reader = core.policy.actors["stranger"].token.clone();
    let app = crate::server::router_with_desktop(core, Some(address.port()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let base = format!("http://{address}");
    let client = reqwest::Client::new();
    let desktop = |method, path: &str| {
        client
            .request(method, format!("{base}{path}"))
            .header(
                "user-agent",
                "AppleWebKit/605 Safari/605 SoulsteadsDesktop/forge",
            )
            .header("x-soulsteads-desktop", "1")
            .header("origin", &base)
    };
    let login = || async {
        let response = desktop(reqwest::Method::POST, "/api/browser/session")
            .bearer_auth(&reader)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let cookie = response.headers()["set-cookie"].to_str().unwrap();
        assert!(cookie.contains("; Path=/api; Max-Age=3600; HttpOnly; SameSite=Strict"));
        let cookie = cookie.split(';').next().unwrap().to_owned();
        let body: Value = response.json().await.unwrap();
        assert!(body.get("session").is_none());
        (cookie, body["desktop_session"].as_str().unwrap().to_owned())
    };
    let (old_cookie, old_binding) = login().await;
    let (cookie, binding) = login().await;
    let resume = || desktop(reqwest::Method::GET, "/api/browser/session").header("cookie", &cookie);
    let response = resume().send().await.unwrap();
    assert_eq!(response.status(), 200);
    assert!(!response.headers().contains_key("set-cookie"));
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"desktop_session":binding})
    );
    let read = || desktop(reqwest::Method::POST, "/api").json(&json!({"method":"skills"}));
    let raw = cookie.split_once('=').unwrap().1;
    assert_eq!(
        read()
            .header("authorization", format!("ForgeSession {raw}"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        read()
            .header("authorization", format!("ForgeDesktopCookie {raw}"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        read()
            .header("authorization", format!("DesktopSession {binding}"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        read()
            .header("cookie", &old_cookie)
            .header("authorization", format!("DesktopSession {binding}"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let authorized = || {
        read()
            .header("cookie", &cookie)
            .header("authorization", format!("DesktopSession {binding}"))
    };
    assert_eq!(
        authorized()
            .header("x-forwarded-proto", "https")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(authorized().send().await.unwrap().status(), 200);
    let logout = |binding: &str| {
        desktop(reqwest::Method::DELETE, "/api/browser/session")
            .header("cookie", &cookie)
            .header("authorization", format!("DesktopSession {binding}"))
    };
    let stale = logout(&old_binding).send().await.unwrap();
    assert_eq!(stale.status(), 401);
    assert!(!stale.headers().contains_key("set-cookie"));
    let end = logout(&binding).send().await.unwrap();
    assert_eq!(end.status(), 204);
    assert!(
        end.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    assert_eq!(resume().send().await.unwrap().status(), 401);
}

#[tokio::test]
async fn api_only_hides_dashboard_and_keeps_service_authentication() {
    let (_home, core) = core();
    enable_mcp(&core);
    let app = crate::server::router_with_ui(core, None, false);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::new();
    let base = format!("http://{address}");
    for (method, path) in [
        (reqwest::Method::GET, "/"),
        (reqwest::Method::GET, "/assets/dashboard.js"),
        (reqwest::Method::GET, "/plugins/test/assets/page.js"),
        (reqwest::Method::POST, "/setup/open"),
        (reqwest::Method::GET, "/api/browser/session"),
        (reqwest::Method::POST, "/api/browser/session"),
        (reqwest::Method::GET, "/api/browser/account"),
        (reqwest::Method::POST, "/api/browser/account"),
        (reqwest::Method::POST, "/api/browser/account/login"),
        (reqwest::Method::POST, "/api/browser/account/local"),
        (reqwest::Method::GET, "/api/settings/storage"),
        (reqwest::Method::POST, "/api/settings/storage/preview"),
        (reqwest::Method::POST, "/api/settings/storage/apply"),
        (reqwest::Method::POST, "/api/settings/storage/cancel"),
    ] {
        let response = client
            .request(method, format!("{base}{path}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND, "{path}");
    }
    // These service routes remain registered; a wrong method never executes
    // a hook, dispatches a plugin or performs an external effect.
    for path in ["/hooks/github", "/api/stream"] {
        let response = client.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::METHOD_NOT_ALLOWED);
    }
    let response = client
        .get(format!("{base}/api/plugins/test/fixture"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    let request = || {
        client
            .post(format!("{base}/api"))
            .json(&json!({"method":"snapshot"}))
    };
    let response = request().send().await.unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    assert_eq!(
        response.headers()["content-security-policy"],
        crate::server::CSP
    );
    // This fixture deliberately has no native DBOS client. Authentication
    // succeeds, but a scheduler-backed snapshot must remain unavailable.
    let response = request()
        .bearer_auth("s".repeat(32))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"ok":false,"error":"Service unavailable; inspect scoped state and operator configuration"})
    );

    // Independently exercise an authenticated, read-only API operation that
    // does not require a native DBOS client or register a schedule.
    let preview = || {
        client
            .post(format!("{base}/api"))
            .json(&json!({"method":"schedule_preview","params":{"cron":"0 0 9 * * 0","tz":"UTC","count":1}}))
    };
    assert_eq!(
        preview().send().await.unwrap().status(),
        reqwest::StatusCode::FORBIDDEN
    );
    let response = preview()
        .bearer_auth("s".repeat(32))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["ok"], true);
    assert_eq!(body["result"]["valid"], true);
    let initialize = || {
        mcp_request(
            &client,
            &base,
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},
                "clientInfo":{"name":"forge-test","version":"1"}}),
        )
    };
    assert_eq!(initialize().send().await.unwrap().status(), 401);
    assert_eq!(
        initialize()
            .bearer_auth("invalid")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        initialize()
            .bearer_auth("s".repeat(32))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    task.abort();
}
