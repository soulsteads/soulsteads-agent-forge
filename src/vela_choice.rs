//! Bounded, opt-in Vela workflow choice. The result is data, never authority.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, time::Duration};

pub(crate) const KIND: &str = "vela_choice";
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}
impl Config {
    pub(crate) fn port(&self) -> Option<u16> {
        (self.enabled == Some(true))
            .then_some(self.port.unwrap_or(crate::local_decision::DEFAULT_PORT))
    }
}
pub(crate) fn catalog() -> Value {
    json!({"description":"Opt-in local Vela choice. Returns only an allowed ID; abstention stops the workflow. Never approves or grants an action.",
        "schema":{"type":"object","properties":{
          "state":{"type":"string","minLength":1,"maxLength":8192},
          "choices":{"type":"array","minItems":2,"maxItems":12,"items":{"type":"object","properties":{
            "id":{"type":"string","minLength":1,"maxLength":48,"pattern":"^[A-Za-z0-9_]+$"},
            "description":{"type":"string","minLength":1,"maxLength":512}},"required":["id","description"],"additionalProperties":false}},
          "timeout_ms":{"type":"integer","minimum":100,"maximum":12000}},
          "required":["state","choices"],"additionalProperties":false}})
}
/// At authoring, only state may be a flow reference; choices and timeout stay literal.
pub(crate) fn validate(input: &Map<String, Value>, authored: bool) -> Result<()> {
    ensure!(
        input
            .keys()
            .all(|key| ["state", "choices", "timeout_ms"].contains(&key.as_str())),
        "unsupported Vela choice field"
    );
    match input.get("state") {
        Some(Value::String(state)) => ensure!(
            !state.trim().is_empty() && state.len() <= 8192 && !state.contains('\0'),
            "Vela state must be nonempty and at most 8192 bytes"
        ),
        Some(Value::Object(reference))
            if authored
                && reference.len() == 1
                && reference.get("$ref").is_some_and(Value::is_string) => {}
        _ => anyhow::bail!("Vela state must be text or a typed workflow reference"),
    }
    if let Some(timeout) = input.get("timeout_ms") {
        ensure!(
            timeout.as_u64().is_some_and(|v| (100..=12000).contains(&v)),
            "Vela timeout must be 100 to 12000 milliseconds"
        );
    }
    let choices = input
        .get("choices")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("Vela choices are required"))?;
    ensure!(
        (2..=12).contains(&choices.len()),
        "Vela needs 2 to 12 literal choices"
    );
    let mut seen = BTreeSet::new();
    for choice in choices {
        let choice = choice
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Vela choice must be an object"))?;
        ensure!(
            choice.len() == 2 && choice.contains_key("id") && choice.contains_key("description"),
            "Vela choice needs only id and description"
        );
        let id = choice["id"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Vela choice ID must be text"))?;
        let description = choice["description"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Vela choice description must be text"))?;
        ensure!(
            (1..=48).contains(&id.len())
                && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                && seen.insert(id),
            "Vela choice IDs must be unique ASCII letters, numbers or underscores"
        );
        ensure!(
            !description.trim().is_empty()
                && description.len() <= 512
                && !description.chars().any(char::is_control)
                && !description.contains("${"),
            "Vela choice descriptions must be literal, nonempty and at most 512 bytes"
        );
    }
    Ok(())
}
pub(crate) async fn choose(port: u16, input: &Value) -> Result<Value> {
    let input = input
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Vela choice input must be an object"))?;
    validate(input, false)?;
    let state = input["state"].as_str().expect("validated state");
    let choices: Vec<(&str, &str)> = input["choices"]
        .as_array()
        .expect("validated choices")
        .iter()
        .map(|choice| {
            (
                choice["id"].as_str().unwrap(),
                choice["description"].as_str().unwrap(),
            )
        })
        .collect();
    let timeout = Duration::from_millis(
        input
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(8000),
    );
    let decision = crate::local_decision::choose(port, state, &choices, timeout).await?;
    Ok(
        json!({"abstained":decision.choice.is_none(), "choice":decision.choice, "confidence":decision.confidence}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn valid() -> Value {
        json!({"state":"A synthetic task", "choices":[{"id":"standard","description":"Routine review"},{"id":"escalated","description":"Closer review"}]})
    }
    #[test]
    fn requires_literal_unique_bounded_choices_and_valid_state() {
        let input = valid();
        assert!(validate(input.as_object().unwrap(), true).is_ok());
        for bad in [
            json!({"state":"x","choices":[{"id":"same","description":"one"},{"id":"same","description":"two"}]}),
            json!({"state":"x","choices":[{"id":"one","description":"${/params/value}"},{"id":"two","description":"two"}]}),
            json!({"state":"x","port":9999,"choices":[{"id":"one","description":"one"},{"id":"two","description":"two"}]}),
            json!({"state":"x","timeout_ms":99,"choices":[{"id":"one","description":"one"},{"id":"two","description":"two"}]}),
            json!({"state":"é".repeat(4097),"choices":[{"id":"one","description":"one"},{"id":"two","description":"two"}]}),
        ] {
            assert!(validate(bad.as_object().unwrap(), true).is_err());
        }
        let mut referenced = valid();
        referenced["state"] = json!({"$ref":"/params/task"});
        assert!(validate(referenced.as_object().unwrap(), true).is_ok());
        assert!(validate(referenced.as_object().unwrap(), false).is_err());
        assert_eq!(Config::default().port(), None);
        assert_eq!(
            Config {
                enabled: Some(true),
                port: None
            }
            .port(),
            Some(crate::local_decision::DEFAULT_PORT)
        );
    }
}
