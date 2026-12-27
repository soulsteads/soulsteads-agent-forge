//! Optional, advisory Vela choices on literal IPv4 loopback. No discovery outside
//! the configured port, no bearer tokens, no redirects, no logs and no retries.
//! A caller must allowlist inputs before choosing and revalidate before acting.
use crate::strict_json;
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::{json, Map, Value};
use std::{fmt, time::Duration};

pub const DEFAULT_PORT: u16 = 8080;
const MAX_RESPONSE: usize = 32 * 1024;
const ARTIFACT: &str = "/models/vela-0.3b";
const ENDPOINT: &str = "/api/v1/diagnostics/models/systemone";

/// An abstention is distinct from an unreachable or incompatible local service.
/// An ID can only come from the caller's exact, case-sensitive set.
#[derive(Clone, PartialEq)]
pub struct Decision {
    pub choice: Option<String>,
    pub confidence: f64,
}

impl fmt::Debug for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decision")
            .field("selected", &self.choice.is_some())
            .field("confidence", &self.confidence)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    Unavailable,
    Incompatible,
    Deadline,
    InvalidResponse,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidInput => "Check the local port, timeout, task and available choices.",
            Self::Unavailable => "The local decision service is unavailable.",
            Self::Incompatible => "The primary Vela choice model is missing or not ready.",
            Self::Deadline => "The local decision service took too long.",
            Self::InvalidResponse => "The local decision service returned an invalid answer.",
        })
    }
}

impl std::error::Error for Error {}

fn payload(state: &str, choices: &[(&str, &str)]) -> Result<Value, Error> {
    if !(2..=12).contains(&choices.len())
        || state.len() > 8192
        || state.trim().is_empty()
        || state.contains('\0')
    {
        return Err(Error::InvalidInput);
    }
    let mut criteria = Map::new();
    for &(id, description) in choices {
        if !(1..=48).contains(&id.len())
            || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || description.len() > 512
            || description.trim().is_empty()
            || description.chars().any(char::is_control)
            || criteria
                .insert(id.to_owned(), Value::from(description))
                .is_some()
        {
            return Err(Error::InvalidInput);
        }
    }
    Ok(json!({
        "deployment":"primary", "expected_artifact":ARTIFACT,
        "request":{"model":"primary","state":state,
                   "questions":{"task":{"type":"choice","criteria":criteria}}}
    }))
}

fn transport(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Deadline
    } else {
        Error::Unavailable
    }
}

async fn exchange(request: RequestBuilder) -> Result<Value, Error> {
    let mut response = request.send().await.map_err(transport)?;
    if response.status() != StatusCode::OK {
        return Err(Error::Unavailable);
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_RESPONSE as u64)
        || !response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                v.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .eq_ignore_ascii_case("application/json")
            })
    {
        return Err(Error::InvalidResponse);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport)? {
        if chunk.len() > MAX_RESPONSE - bytes.len() {
            return Err(Error::InvalidResponse);
        }
        bytes.extend_from_slice(&chunk);
    }
    strict_json::parse_object(&bytes)
        .map(|object| Value::Object(object.into_map()))
        .map_err(|_| Error::InvalidResponse)
}

fn ready(body: &Value) -> bool {
    let Some(deployments) = body["deployments"].as_array() else {
        return false;
    };
    let mut primary = deployments.iter().filter(|item| item["id"] == "primary");
    let Some(deployment) = primary.next() else {
        return false;
    };
    primary.next().is_none()
        && deployment["model"] == "primary"
        && deployment["family"] == "vela2"
        && deployment["ready"] == true
        && deployment["artifact"] == ARTIFACT
        && deployment["question_types"]
            .as_array()
            .is_some_and(|types| types.iter().any(|t| t == "choice"))
}

fn probability(value: &Value) -> Result<f64, Error> {
    value
        .as_f64()
        .filter(|x| (0.0..=1.0).contains(x))
        .ok_or(Error::InvalidResponse)
}

fn parse(body: &Value, choices: &[(&str, &str)]) -> Result<Decision, Error> {
    let answer = &body["answers"]["task"];
    if body["model"] != "primary"
        || body["answers"].as_object().map(Map::len) != Some(1)
        || answer["type"] != "choice"
        || answer["probabilities"].as_object().map(Map::len) != Some(choices.len())
    {
        return Err(Error::InvalidResponse);
    }
    let confidence = probability(&answer["confidence"])?;
    let abstain = probability(&answer["abstain_probability"])?;
    let choice = answer["choice"].as_str().ok_or(Error::InvalidResponse)?;
    let mut sum = 0.0;
    let mut selected = None;
    let mut other = 0.0_f64;
    for &(id, _) in choices {
        let p = probability(&answer["probabilities"][id])?;
        sum += p;
        if id == choice {
            selected = Some(p);
        } else {
            other = other.max(p);
        }
    }
    let p = selected.ok_or(Error::InvalidResponse)?;
    if (sum - 1.0).abs() > 0.001 || p < other {
        return Err(Error::InvalidResponse);
    }
    // Vela's confidence is calibrated separately from the choice probabilities.
    let clear = confidence >= 0.65 && abstain < 0.5 && p >= 0.55 && p - other >= 0.1;
    Ok(Decision {
        choice: clear.then(|| choice.to_owned()),
        confidence,
    })
}

/// Only the supplied task and choice descriptions leave the calling process.
/// The GET check precedes any task upload. Both operations share one deadline.
/// Requires a Tokio runtime with I/O and timers enabled.
pub async fn choose(
    port: u16,
    state: &str,
    choices: &[(&str, &str)],
    timeout: Duration,
) -> Result<Decision, Error> {
    if port == 0 || !(Duration::from_millis(100)..=Duration::from_secs(12)).contains(&timeout) {
        return Err(Error::InvalidInput);
    }
    let body = payload(state, choices)?;
    let url = format!("http://127.0.0.1:{port}{ENDPOINT}");
    tokio::time::timeout(timeout, async {
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .timeout(timeout)
            .build()
            .map_err(transport)?;
        if !ready(&exchange(client.get(&url)).await?) {
            return Err(Error::Incompatible);
        }
        let request = client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
        parse(&exchange(request).await?, choices)
    })
    .await
    .map_err(|_| Error::Deadline)?
}
