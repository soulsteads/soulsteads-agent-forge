//! Portable settings for explicitly enrolled products. A snapshot includes
//! only editable, non-credential data. Product adapters own field admission.
//! This module never resolves a path, loads configuration or authorizes edits.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt, str::FromStr};

/// Identifiers for settings, independent of product-specific file layouts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Product {
    Manager,
    Home,
    Messaging,
    Router,
    Harness,
    Computer,
    Acp,
    ChatConnector,
    Gateway,
    Forge,
    Skillstore,
    Workboard,
}

impl Product {
    pub const ALL: [Self; 12] = [
        Self::Manager,
        Self::Home,
        Self::Messaging,
        Self::Router,
        Self::Harness,
        Self::Computer,
        Self::Acp,
        Self::ChatConnector,
        Self::Gateway,
        Self::Forge,
        Self::Skillstore,
        Self::Workboard,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manager => "manager",
            Self::Home => "home",
            Self::Messaging => "messaging",
            Self::Router => "router",
            Self::Harness => "harness",
            Self::Computer => "computer",
            Self::Acp => "acp",
            Self::ChatConnector => "chat-connector",
            Self::Gateway => "gateway",
            Self::Forge => "forge",
            Self::Skillstore => "skillstore",
            Self::Workboard => "workboard",
        }
    }
}

impl fmt::Display for Product {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Product {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        Self::ALL
            .into_iter()
            .find(|p| p.as_str() == s)
            .ok_or(Error::Product)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
pub enum FieldValue {
    Boolean(bool),
    Integer(i64),
    Text(String),
    TextList(Vec<String>),
    Choice(String),
}

// Never log saved or proposed values via derived Debug implementations.
impl fmt::Debug for FieldValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FieldValue(<redacted>)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChoiceOption {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Constraint {
    Boolean,
    Integer {
        min: i64,
        max: i64,
    },
    Text {
        min_bytes: usize,
        max_bytes: usize,
    },
    TextList {
        max_items: usize,
        max_item_bytes: usize,
    },
    Choice {
        options: Vec<ChoiceOption>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub value: FieldValue,
    pub constraint: Constraint,
    pub restart_required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub field: String,
    pub value: FieldValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Product,
    Field,
    Constraint,
    Value,
    ChangeCount,
    Duplicate,
    Unknown,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Product => "Choose a supported product.",
            Self::Field => "The settings list or a field descriptor is invalid.",
            Self::Constraint => "The available settings have invalid limits or choices.",
            Self::Value => "Check the setting type, limits and allowed choices.",
            Self::ChangeCount => "Submit between one and 64 settings.",
            Self::Duplicate => "Specify each setting once.",
            Self::Unknown => "A setting is unavailable. Refresh the settings list.",
        })
    }
}

impl std::error::Error for Error {}

fn identifier(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

fn text(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len())
        && !value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

fn label(value: &str) -> bool {
    text(value, 1, 256) && !value.trim().is_empty()
}

impl Constraint {
    fn valid(&self) -> bool {
        match self {
            Self::Boolean => true,
            // Round-trip exactly through JSON in the browser.
            Self::Integer { min, max } => {
                min <= max && *min >= -9_007_199_254_740_991 && *max <= 9_007_199_254_740_991
            }
            Self::Text {
                min_bytes,
                max_bytes,
            } => min_bytes <= max_bytes && (1..=4096).contains(max_bytes),
            Self::TextList {
                max_items,
                max_item_bytes,
            } => (1..=256).contains(max_items) && (1..=4096).contains(max_item_bytes),
            Self::Choice { options } => {
                let mut ids = HashSet::new();
                (1..=128).contains(&options.len())
                    && options.iter().all(|option| {
                        identifier(&option.id) && label(&option.label) && ids.insert(&option.id)
                    })
            }
        }
    }

    fn accepts(&self, value: &FieldValue) -> bool {
        match (self, value) {
            (Self::Boolean, FieldValue::Boolean(_)) => true,
            (Self::Integer { min, max }, FieldValue::Integer(v)) => min <= v && v <= max,
            (
                Self::Text {
                    min_bytes,
                    max_bytes,
                },
                FieldValue::Text(v),
            ) => text(v, *min_bytes, *max_bytes),
            (
                Self::TextList {
                    max_items,
                    max_item_bytes,
                },
                FieldValue::TextList(items),
            ) => {
                items.len() <= *max_items
                    && items
                        .iter()
                        .all(|s| text(s, 1, *max_item_bytes) && !s.trim().is_empty())
            }
            (Self::Choice { options }, FieldValue::Choice(v)) => {
                options.iter().any(|option| &option.id == v)
            }
            _ => false,
        }
    }
}

/// Validate the whole product projection, including current values. Callers
/// must also bound transport bytes before deserialization.
pub fn validate_snapshot(snapshot: &Snapshot) -> Result<(), Error> {
    if snapshot.fields.len() > 256 {
        return Err(Error::Field);
    }
    let mut seen = HashSet::new();
    for field in &snapshot.fields {
        if !identifier(&field.id) || !label(&field.label) {
            return Err(Error::Field);
        }
        if !seen.insert(&field.id) {
            return Err(Error::Duplicate);
        }
        if !field.constraint.valid() {
            return Err(Error::Constraint);
        }
        if !field.constraint.accepts(&field.value) {
            return Err(Error::Value);
        }
    }
    Ok(())
}

/// Check each requested value against an authoritative host projection, never
/// against constraints supplied by a browser or another untrusted caller.
pub fn validate_changes(snapshot: &Snapshot, changes: &[Change]) -> Result<(), Error> {
    validate_snapshot(snapshot)?;
    if !(1..=64).contains(&changes.len()) {
        return Err(Error::ChangeCount);
    }
    let mut seen = HashSet::new();
    for change in changes {
        if !seen.insert(&change.field) {
            return Err(Error::Duplicate);
        }
        let field = snapshot
            .fields
            .iter()
            .find(|f| f.id == change.field)
            .ok_or(Error::Unknown)?;
        if !field.constraint.accepts(&change.value) {
            return Err(Error::Value);
        }
    }
    Ok(())
}
