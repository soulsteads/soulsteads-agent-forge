//! Pure, bounded JSON object parsing for configuration inputs.
//!
//! Products own file admission, location/override precedence, schemas, extensions,
//! validation and credential handling. This crate never reads files, resolves
//! environment references, starts a service or logs configuration data.
#![forbid(unsafe_code)]

use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::{value::RawValue, Map, Value};
use std::{cell::Cell, fmt};

/// Hard upper bound in bytes, including surrounding whitespace. Callers must
/// independently bound any file or request read before allocating the input.
pub const MAX_JSON_BYTES: usize = 1024 * 1024;
/// Maximum nested object/array containers, counting the root as one.
pub const MAX_JSON_DEPTH: usize = 64;

/// Fixed public diagnostic categories. No category retains parser error text,
/// source position, raw key, value, file path, or input bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    TooLarge,
    TooDeep,
    InvalidJson,
    ExpectedObject,
    DuplicateKey,
}

impl ConfigError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::TooLarge => "too_large",
            Self::TooDeep => "too_deep",
            Self::InvalidJson => "invalid_json",
            Self::ExpectedObject => "expected_object",
            Self::DuplicateKey => "duplicate_key",
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::TooLarge => "Configuration exceeds the JSON input limit.",
            Self::TooDeep => "Configuration exceeds the JSON nesting limit.",
            Self::InvalidJson => "Correct the JSON syntax or unsupported value.",
            Self::ExpectedObject => "Use a JSON object at the configuration root.",
            Self::DuplicateKey => "Remove repeated keys from the configuration objects.",
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ConfigError {}

/// Parsed object whose ordinary Debug representation is deliberately redacted.
/// Explicit map access exposes the original values to the product; those values
/// may contain secrets and must not be logged or serialized into diagnostics.
pub struct ConfigObject(Map<String, Value>);

impl ConfigObject {
    pub fn as_map(&self) -> &Map<String, Value> {
        &self.0
    }

    pub fn into_map(self) -> Map<String, Value> {
        self.0
    }
}

impl fmt::Debug for ConfigObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConfigObject(<redacted>)")
    }
}

/// Parse a complete UTF-8 JSON object with bounded input and nesting, rejecting
/// duplicate decoded member names in all objects, including inside arrays.
///
/// Size and depth checks are performed before full syntax parsing. For malformed
/// input which also exceeds a safety limit, the limit may be reported first.
/// A syntactically valid non-object root returns ExpectedObject. The parser
/// performs no coercion, environment expansion or product-schema validation.
pub fn parse_object(input: &[u8]) -> Result<ConfigObject, ConfigError> {
    if input.len() > MAX_JSON_BYTES {
        return Err(ConfigError::TooLarge);
    }
    let text = std::str::from_utf8(input).map_err(|_| ConfigError::InvalidJson)?;
    check_depth(text.as_bytes())?;

    // Borrow the validated raw value. Raw fragments let the visitor dispatch on
    // their actual JSON type, even if a consumer enables serde_json's optional
    // arbitrary_precision or preserve_order feature elsewhere in its workspace.
    let raw = serde_json::from_str::<&RawValue>(text).map_err(|_| ConfigError::InvalidJson)?;
    if !raw.get().starts_with('{') {
        return Err(ConfigError::ExpectedObject);
    }
    let failure = Cell::new(ConfigError::InvalidJson);
    let value = parse_raw(raw, &failure).map_err(|_| failure.get())?;
    match value {
        Value::Object(map) => Ok(ConfigObject(map)),
        _ => Err(ConfigError::ExpectedObject),
    }
}

// This is a structural depth safety preflight, not a second JSON grammar.
// Quote/escape tracking excludes structural bytes in string literals.
// serde_json is the authority for actual syntax and matched delimiters.
fn check_depth(input: &[u8]) -> Result<(), ConfigError> {
    let mut depth = 0usize;
    let mut string = false;
    let mut escaped = false;
    for &byte in input {
        if string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                string = false;
            }
        } else {
            match byte {
                b'"' => string = true,
                b'{' | b'[' => {
                    depth += 1;
                    if depth > MAX_JSON_DEPTH {
                        return Err(ConfigError::TooDeep);
                    }
                }
                b'}' | b']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    Ok(())
}

const INTERNAL_ERROR: &str = "invalid configuration value";

fn parse_raw(raw: &RawValue, failure: &Cell<ConfigError>) -> serde_json::Result<Value> {
    let input = raw.get();
    let mut de = serde_json::Deserializer::from_str(input);
    let value = match input.as_bytes().first() {
        Some(b'{') => de.deserialize_map(StrictVisitor { failure })?,
        Some(b'[') => de.deserialize_seq(StrictVisitor { failure })?,
        _ => return serde_json::from_str(input),
    };
    de.end()?;
    Ok(value)
}

struct StrictVisitor<'a> {
    failure: &'a Cell<ConfigError>,
}

impl<'de> Visitor<'de> for StrictVisitor<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON container with unique object members")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut fields = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if fields.contains_key(&key) {
                self.failure.set(ConfigError::DuplicateKey);
                return Err(de::Error::custom(INTERNAL_ERROR));
            }
            let raw = map.next_value::<&RawValue>()?;
            let value =
                parse_raw(raw, self.failure).map_err(|_| de::Error::custom(INTERNAL_ERROR))?;
            fields.insert(key, value);
        }
        Ok(Value::Object(fields))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(raw) = seq.next_element::<&RawValue>()? {
            values
                .push(parse_raw(raw, self.failure).map_err(|_| de::Error::custom(INTERNAL_ERROR))?);
        }
        Ok(Value::Array(values))
    }
}
