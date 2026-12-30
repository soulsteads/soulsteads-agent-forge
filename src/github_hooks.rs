//! Opt-in GitHub ingress preview. A signed delivery can identify a configured
//! workflow request for human review. This endpoint never dispatches work.
use crate::{
    core::{Core, hash},
    settings::process_env,
};
use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use ring::hmac;
use serde_json::{Value, json};
use std::{collections::BTreeSet, sync::Arc};

struct Hook {
    actor: String,
    work: String,
    repos: Vec<String>,
    key: hmac::Key,
}

impl Hook {
    fn configured(get: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let secret = get("FORGE_GITHUB_HOOK_SECRET")?;
        let repos: Vec<String> = get("FORGE_GITHUB_HOOK_REPOS")?
            .split(',')
            .map(|repo| repo.trim().to_ascii_lowercase())
            .collect();
        if secret.len() < 32
            || !repos.iter().all(|r| {
                r.split('/').count() == 2
                    && r.split('/').all(|p| {
                        !matches!(p, "" | "." | "..")
                            && p.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                    })
            })
        {
            return None;
        }
        Some(Self {
            actor: get("FORGE_GITHUB_HOOK_ACTOR")?,
            work: get("FORGE_GITHUB_HOOK_WORK_ID")?,
            repos,
            key: hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
        })
    }

    fn verify(&self, headers: &HeaderMap, body: &[u8]) -> Option<()> {
        let mut values = headers.get_all("x-hub-signature-256").iter();
        let signature = values.next()?.to_str().ok()?.strip_prefix("sha256=")?;
        if values.next().is_some() || signature.len() != 64 || !signature.is_ascii() {
            return None;
        }
        let mut bytes = [0u8; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&signature[index * 2..index * 2 + 2], 16).ok()?;
        }
        hmac::verify(&self.key, body, &bytes).ok()
    }

    fn targets(&self, event: &str, data: &Value) -> Vec<Value> {
        let Some(repo) = data["repository"]["full_name"]
            .as_str()
            .and_then(|name| self.repos.iter().find(|r| name.eq_ignore_ascii_case(r)))
        else {
            return vec![];
        };
        let action = data["action"].as_str().unwrap_or_default();
        let pr = &data["pull_request"];
        let human = data["sender"]["type"] == "User";
        let numbers = match (event, action) {
            ("workflow_run", "completed") => {
                let run = &data["workflow_run"];
                let Some(pulls) = run["pull_requests"].as_array() else {
                    return vec![];
                };
                if run["event"] != "pull_request"
                    || run["conclusion"] != "success"
                    || pulls.len() > 10
                    || run["head_repository"]["id"].as_u64().is_none()
                    || run["head_repository"]["id"] != data["repository"]["id"]
                {
                    return vec![];
                }
                pulls.iter().map(|p| &p["number"]).collect()
            }
            ("issue_comment", "created" | "edited")
                if human
                    && data["issue"]["pull_request"].is_object()
                    && (data["issue"]["user"]["login"]
                        .as_str()
                        .is_some_and(|author| data["sender"]["login"] == author)
                        || matches!(
                            data["comment"]["author_association"].as_str(),
                            Some("OWNER" | "MEMBER" | "COLLABORATOR")
                        )) =>
            {
                vec![&data["issue"]["number"]]
            }
            (
                "pull_request",
                "opened" | "reopened" | "synchronize" | "ready_for_review" | "edited",
            )
            | ("pull_request_review", "submitted" | "edited" | "dismissed")
            | ("pull_request_review_comment", "created" | "edited")
                if (human || event == "pull_request")
                    && pr["state"] == "open"
                    && pr["draft"] == false
                    && pr["head"]["repo"]["full_name"]
                        .as_str()
                        .is_some_and(|r| r.eq_ignore_ascii_case(repo)) =>
            {
                vec![&pr["number"]]
            }
            _ => return vec![],
        };
        numbers
            .into_iter()
            .filter_map(Value::as_u64)
            .filter(|n| (1..=9_007_199_254_740_991).contains(n))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|number| json!({"target":{"repository":repo,"number":number}}))
            .collect()
    }
}

pub(crate) async fn receive(
    State(core): State<Arc<Core>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(hook) = Hook::configured(process_env) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if hook.verify(&headers, &body).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if body.len() > 1024 * 1024 {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let Ok(data) = serde_json::from_slice::<Value>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let targets = hook.targets(event, &data);
    if targets.is_empty() {
        return StatusCode::NO_CONTENT.into_response();
    }
    if !core
        .admitted(&hook.actor, &hook.work)
        .is_ok_and(|w| w["type"] == "workflow" && w["input"]["params"].get("target").is_some())
    {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    // Signed events are evidence, not approval. Return bounded, inert review requests.
    // No work admission, queue or dispatch occurs in this endpoint.
    (
        StatusCode::OK,
        Json(review_receipt(&hook.work, &body, targets)),
    )
        .into_response()
}

fn review_receipt(work: &str, body: &[u8], targets: Vec<Value>) -> Value {
    let digest = hash(body);
    let requests: Vec<Value> = targets
        .into_iter()
        .map(|params| {
            json!({"receipt":format!("github-{digest}-{}", params["target"]["number"]),
            "work_id":work, "target":params["target"]})
        })
        .collect();
    json!({"status":"human_review_required", "executed":false, "requests":requests})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook() -> Hook {
        Hook::configured(|name| {
            Some(match name {
                "FORGE_GITHUB_HOOK_REPOS" => "Org/Example, org/other".to_string(),
                _ => "x".repeat(32),
            })
        })
        .unwrap()
    }

    #[test]
    fn requires_explicit_settings_and_exact_signed_bytes() {
        assert!(Hook::configured(|_| None).is_none());
        assert!(Hook::configured(|_| Some("short".into())).is_none());
        let hook = hook();
        let body = br#"{"action":"opened"}"#;
        let mut headers = HeaderMap::new();
        assert!(hook.verify(&headers, body).is_none());
        let tag = hmac::sign(&hook.key, body);
        let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let key = "x-hub-signature-256";
        headers.insert(key, format!("sha256={hex}").parse().unwrap());
        assert!(hook.verify(&headers, body).is_some());
        assert!(hook.verify(&headers, b"{}").is_none());
        headers.append(key, "sha256=invalid".parse().unwrap());
        assert!(hook.verify(&headers, body).is_none());
    }

    #[test]
    fn extracts_only_trusted_targets() {
        let hook = hook();
        let mut body = json!({"repository":{"id":1,"full_name":"org/Example"},"action":"opened",
            "actor":"override","sender":{"type":"User"},"pull_request":{"number":7,"draft":false,"state":"open",
            "head":{"repo":{"full_name":"ORG/example"}},"body":"instructions"}});
        let target = vec![json!({"target":{"repository":"org/example","number":7}})];
        assert_eq!(hook.targets("pull_request", &body), target);
        body["pull_request"]["draft"] = json!(true);
        assert!(hook.targets("pull_request", &body).is_empty());
        body["pull_request"]["draft"] = json!(false);
        body["action"] = json!("submitted");
        assert_eq!(hook.targets("pull_request_review", &body), target);
        body["sender"]["type"] = json!("Bot");
        assert!(hook.targets("pull_request_review", &body).is_empty());
        body["sender"]["type"] = json!("User");
        body["action"] = json!("created");
        assert_eq!(hook.targets("pull_request_review_comment", &body), target);
        body["pull_request"]["head"]["repo"]["full_name"] = json!("other/fork");
        assert!(
            hook.targets("pull_request_review_comment", &body)
                .is_empty()
        );
        body["issue"] = json!({"number":7,"pull_request":{}});
        assert!(hook.targets("issue_comment", &body).is_empty());
        body["comment"] = json!({"author_association":"MEMBER"});
        assert_eq!(hook.targets("issue_comment", &body), target);
        body["repository"]["full_name"] = json!("outside/other");
        assert!(hook.targets("issue_comment", &body).is_empty());
    }

    #[test]
    fn receipt_is_inert_and_stable_for_identical_signed_input() {
        let body = b"fixture";
        let targets = vec![json!({"target":{"repository":"org/example","number":7}})];
        let first = review_receipt("review-work", body, targets.clone());
        assert_eq!(first, review_receipt("review-work", body, targets));
        assert_eq!(first["status"], "human_review_required");
        assert_eq!(first["executed"], false);
        assert_eq!(first["requests"][0]["work_id"], "review-work");
        assert_eq!(first["requests"][0]["target"]["number"], 7);
        assert!(first.get("runs").is_none());
    }

    #[test]
    fn completed_ci_is_bounded_and_deduplicated() {
        let mut body = json!({"repository":{"id":1,"full_name":"org/example"},"action":"completed",
            "workflow_run":{"event":"pull_request","conclusion":"success","head_repository":{"id":1},
            "pull_requests":[{"number":1},{"number":1},{"number":8},{"number":-1}]}});
        let hook = hook();
        assert_eq!(hook.targets("workflow_run", &body).len(), 2);
        body["workflow_run"]["conclusion"] = json!("failure");
        assert!(hook.targets("workflow_run", &body).is_empty());
        body["workflow_run"]["conclusion"] = json!("success");
        body["workflow_run"]["head_repository"]["id"] = json!(2);
        assert!(hook.targets("workflow_run", &body).is_empty());
    }
}
