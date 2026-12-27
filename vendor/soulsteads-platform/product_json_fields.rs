//! Source-preserving edits of a product-authorized JSON object member.
//!
//! The caller chooses the member path and validates the product schema.
//! This module is also embeddable beside the strict JSON component.

use crate::strict_json::{self, ConfigError, MAX_JSON_DEPTH};
use serde_json::{value::RawValue, Map, Value};
use std::{collections::BTreeMap, error::Error as StdError, fmt, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Document(ConfigError),
    InvalidPath,
    ExpectedObject,
    EditMismatch,
}

impl From<ConfigError> for Error {
    fn from(error: ConfigError) -> Self {
        Self::Document(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(error) => fmt::Display::fmt(error, f),
            Self::InvalidPath => f.write_str("select a bounded JSON object member path"),
            Self::ExpectedObject => f.write_str("a selected JSON parent must be an object"),
            Self::EditMismatch => f.write_str("could not isolate the JSON member edit"),
        }
    }
}

impl StdError for Error {}

/// Replace a member and preserve all bytes outside the value span. Missing
/// object parents are inserted together with the member. Arrays are treated as
/// complete values. An equal value leaves the document byte-for-byte intact.
/// Invalid documents or updates leave `source` unchanged.
pub fn put_field(source: &mut String, path: &[&str], value: &Value) -> Result<(), Error> {
    let (key, parents) = path.split_last().ok_or(Error::InvalidPath)?;
    if path.len() > MAX_JSON_DEPTH {
        return Err(Error::InvalidPath);
    }
    let mut expected = strict_json::parse_object(source.as_bytes())?.into_map();
    let table = parents.iter().try_fold(&mut expected, |table, part| {
        table
            .entry(*part)
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or(Error::ExpectedObject)
    })?;
    if table.get(*key) == Some(value) {
        return Ok(());
    }
    table.insert((*key).into(), value.clone());

    let root: &RawValue =
        serde_json::from_str(source).map_err(|_| Error::Document(ConfigError::InvalidJson))?;
    let (range, replacement) = locate(source, root, path, value)?;
    let mut candidate = source.clone();
    candidate.replace_range(range, &replacement);
    if strict_json::parse_object(candidate.as_bytes())?.as_map() != &expected {
        return Err(Error::EditMismatch);
    }
    *source = candidate;
    Ok(())
}

fn locate(
    source: &str,
    object: &RawValue,
    path: &[&str],
    value: &Value,
) -> Result<(Range<usize>, String), Error> {
    let (key, parents) = path.split_first().ok_or(Error::InvalidPath)?;
    let fields: BTreeMap<String, &RawValue> =
        serde_json::from_str(object.get()).map_err(|_| Error::ExpectedObject)?;
    match fields.get(*key) {
        Some(field) if parents.is_empty() => {
            let start = offset(source, field);
            Ok((start..start + field.get().len(), value.to_string()))
        }
        Some(object) => locate(source, object, parents, value),
        None => {
            let nested = parents.iter().rev().fold(value.to_string(), |value, key| {
                format!("{{{}: {value}}}", Value::from(*key))
            });
            let entry = format!("{}: {nested}", Value::from(*key));
            Ok(insert_member(source, object, &entry))
        }
    }
}

fn offset(source: &str, part: &RawValue) -> usize {
    // A borrowed RawValue points into the source used by serde_json to parse it.
    part.get().as_ptr().addr() - source.as_ptr().addr()
}

fn insert_member(source: &str, object: &RawValue, entry: &str) -> (Range<usize>, String) {
    let raw = object.get();
    let contents = &raw[1..raw.len() - 1];
    let start = offset(source, object) + 1;
    let first = contents.trim_ascii_start();
    let leading = &contents[..contents.len() - first.len()];
    if first.is_empty() {
        if leading.contains('\n') {
            let line_indent = leading.rsplit('\n').next().unwrap_or("");
            let newline = if leading.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            return (start..start, format!("{newline}{line_indent}  {entry}"));
        }
        let start = start + leading.len();
        return (start..start, entry.to_owned());
    }
    let start = start + leading.len();
    (start..start, format!("{entry},{leading}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn replaces_only_the_selected_value_with_unescaped_field_matching() {
        let original =
            "{\r\n  \"private\": \"µ-value\", \"preferences\": {\"a\\u0062\": 5 }\r\n}\r\n";
        let mut source = original.to_owned();
        put_field(&mut source, &["preferences", "ab"], &json!(5)).unwrap();
        assert_eq!(source, original);
        put_field(&mut source, &["preferences", "ab"], &json!(["choice", 6])).unwrap();
        assert_eq!(source, original.replace("5 }", "[\"choice\",6] }"));
    }

    #[test]
    fn inserts_escaped_members_and_missing_parents_without_reformatting() {
        let mut source = "{\n  \"unrelated\": true\n}\n".to_owned();
        put_field(
            &mut source,
            &["preferences", "view", "quoted\"key"],
            &json!(7),
        )
        .unwrap();
        assert_eq!(
            source,
            "{\n  \"preferences\": {\"view\": {\"quoted\\\"key\": 7}},\n  \"unrelated\": true\n}\n"
        );
    }

    #[test]
    fn refuses_duplicate_ambiguous_and_oversize_edits_without_replacing_source() {
        for (input, path, error) in [
            (
                r#"{"field":[],"field":{}}"#,
                &["field"][..],
                Error::Document(ConfigError::DuplicateKey),
            ),
            (
                r#"{"field":[]}"#,
                &["field", "member"],
                Error::ExpectedObject,
            ),
            (r#"{"field":[]}"#, &[], Error::InvalidPath),
        ] {
            let mut source = input.to_owned();
            assert_eq!(put_field(&mut source, path, &json!(true)), Err(error));
            assert_eq!(source, input);
        }
        let mut source = "{}".to_owned();
        assert_eq!(
            put_field(
                &mut source,
                &["value"],
                &json!("x".repeat(strict_json::MAX_JSON_BYTES))
            ),
            Err(Error::Document(ConfigError::TooLarge))
        );
        assert_eq!(source, "{}");
    }
}
