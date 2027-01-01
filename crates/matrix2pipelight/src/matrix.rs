//! Parsing and normalization of `githubActions.matrix` JSON.
//!
//! Accepted shapes:
//!
//! * `{"include": [...]}` (the `.#githubActions.matrix` output)
//! * `{"matrix": {"include": [...]}}`
//! * the whole `{"checks": ..., "matrix": {"include": [...]}}` flake output
//! * a bare JSON array of entries
//!
//! Entry fields are `name`, `system`, `os` (string or list) and `attr` (usually
//! the full flake path `githubActions.checks.<system>.<name>`). Missing values
//! are derived from the remaining fields.

use std::fmt;

use serde::Deserialize;
use serde_json::Value;

/// A single matrix entry (one attribute x system pair).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatrixEntry {
    /// Pipeline name component, e.g. `build`.
    pub name: String,
    /// Nix system, e.g. `x86_64-linux`.
    pub system: String,
    /// GitHub runner operating system(s) associated with the entry.
    pub os: Vec<String>,
    /// Flake attribute path, e.g. `githubActions.checks.x86_64-linux.build`.
    pub attr: String,
}

/// Errors produced while parsing a matrix.
#[derive(Debug)]
pub enum MatrixError {
    /// The input was not valid JSON or an entry had an invalid type.
    Json(serde_json::Error),
    /// The input was valid JSON but not a usable matrix, or an entry was
    /// missing a required field.
    Invalid(String),
}

impl fmt::Display for MatrixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(f, "invalid matrix JSON: {error}"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for MatrixError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Invalid(_) => None,
        }
    }
}

impl From<serde_json::Error> for MatrixError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

#[derive(Deserialize)]
struct RawEntry {
    name: Option<String>,
    system: Option<String>,
    #[serde(default)]
    os: Option<Value>,
    attr: Option<String>,
}

/// Parse matrix JSON into normalized entries, preserving input order.
pub fn parse_matrix(input: &str) -> Result<Vec<MatrixEntry>, MatrixError> {
    let value: Value = serde_json::from_str(input)?;

    let entries = match value {
        Value::Array(entries) => entries,
        Value::Object(map) => {
            if let Some(include) = map.get("matrix").and_then(|matrix| matrix.get("include")) {
                include.as_array().cloned().ok_or_else(|| {
                    MatrixError::Invalid("`matrix.include` must be an array".to_owned())
                })?
            } else if let Some(include) = map.get("include") {
                include
                    .as_array()
                    .cloned()
                    .ok_or_else(|| MatrixError::Invalid("`include` must be an array".to_owned()))?
            } else {
                return Err(MatrixError::Invalid(
                    "expected a JSON array or an object with `include` / `matrix.include`"
                        .to_owned(),
                ));
            }
        }
        _ => {
            return Err(MatrixError::Invalid(
                "expected a JSON array or an object with `include` / `matrix.include`".to_owned(),
            ));
        }
    };

    if entries.is_empty() {
        return Err(MatrixError::Invalid(
            "matrix contains no entries".to_owned(),
        ));
    }

    entries.into_iter().map(parse_entry).collect()
}

fn parse_entry(entry: Value) -> Result<MatrixEntry, MatrixError> {
    let raw: RawEntry = serde_json::from_value(entry)?;

    let system = raw
        .system
        .filter(|system| !system.trim().is_empty())
        .ok_or_else(|| {
            MatrixError::Invalid("matrix entry is missing a non-empty `system`".to_owned())
        })?;

    let name = match raw.name.as_deref() {
        Some(name) if !name.trim().is_empty() => name.to_owned(),
        _ => raw
            .attr
            .as_deref()
            .and_then(last_segment)
            .ok_or_else(|| {
                MatrixError::Invalid(
                    "matrix entry is missing `name` and has no usable `attr`".to_owned(),
                )
            })?
            .to_owned(),
    };

    let attr = match raw.attr.as_deref() {
        Some(attr) if !attr.trim().is_empty() => attr.to_owned(),
        _ => format!("githubActions.checks.{system}.{name}"),
    };

    let os = parse_os(raw.os, &system)?;

    Ok(MatrixEntry {
        name,
        system,
        os,
        attr,
    })
}

fn parse_os(os: Option<Value>, system: &str) -> Result<Vec<String>, MatrixError> {
    let default = default_os(system);

    let Some(os) = os else {
        return Ok(default);
    };

    match os {
        Value::Null => Ok(default),
        Value::String(os) if os.is_empty() => Ok(default),
        Value::String(os) => Ok(vec![os]),
        Value::Array(items) if items.is_empty() => Ok(default),
        Value::Array(items) => {
            let mut values = Vec::new();
            for item in items {
                match item {
                    Value::String(value) if !value.is_empty() => values.push(value),
                    Value::String(_) => {}
                    _ => {
                        return Err(MatrixError::Invalid(format!(
                            "matrix entry for system `{system}` has a non-string OS entry"
                        )));
                    }
                }
            }
            Ok(if values.is_empty() { default } else { values })
        }
        _ => Err(MatrixError::Invalid(format!(
            "matrix entry for system `{system}` has an invalid `os` value"
        ))),
    }
}

/// Return the last non-empty dot-separated segment of an attribute path.
fn last_segment(attr: &str) -> Option<&str> {
    attr.rsplit('.').find(|segment| !segment.is_empty())
}

/// Default GitHub runner operating system for a Nix system.
///
/// * `x86_64-linux` -> `ubuntu-24.04`
/// * `x86_64-darwin` -> `macos-13`
/// * `aarch64-darwin` -> `macos-14`
/// * `aarch64-linux` -> `ubuntu-24.04-arm`
///
/// Unknown systems get an empty list.
pub fn default_os(system: &str) -> Vec<String> {
    let os = match system {
        "x86_64-linux" => "ubuntu-24.04",
        "x86_64-darwin" => "macos-13",
        "aarch64-darwin" => "macos-14",
        "aarch64-linux" => "ubuntu-24.04-arm",
        _ => return Vec::new(),
    };

    vec![os.to_owned()]
}
