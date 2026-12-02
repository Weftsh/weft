//! Typed reads from `vercel.json` values, each failing with the key's path, as Vercel's own validation does.

use serde_json::{Map, Value};
use weft_ports::ConfigError;

pub(crate) const FILE: &str = "vercel.json";

pub(crate) fn invalid(key: &str, problem: &str) -> ConfigError {
    ConfigError::Invalid { file: FILE.to_owned(), message: format!("`{key}` {problem}") }
}

/// A string, or `None` for `null`.
pub(crate) fn string(key: &str, value: &Value) -> Result<Option<String>, ConfigError> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text.clone())),
        _ => Err(invalid(key, "must be a string")),
    }
}

pub(crate) fn required_string(key: &str, value: Option<&Value>) -> Result<String, ConfigError> {
    match value {
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(invalid(key, "is required and must be a string")),
    }
}

pub(crate) fn boolean(key: &str, value: &Value) -> Result<bool, ConfigError> {
    value.as_bool().ok_or_else(|| invalid(key, "must be true or false"))
}

pub(crate) fn number(key: &str, value: &Value) -> Result<u64, ConfigError> {
    value.as_u64().ok_or_else(|| invalid(key, "must be a whole number"))
}

pub(crate) fn array<'a>(key: &str, value: &'a Value) -> Result<&'a Vec<Value>, ConfigError> {
    value.as_array().ok_or_else(|| invalid(key, "must be a list"))
}

pub(crate) fn object<'a>(key: &str, value: &'a Value) -> Result<&'a Map<String, Value>, ConfigError> {
    value.as_object().ok_or_else(|| invalid(key, "must be an object"))
}

pub(crate) fn strings(key: &str, value: &Value) -> Result<Vec<String>, ConfigError> {
    array(key, value)?
        .iter()
        .enumerate()
        .map(|(i, item)| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid(&format!("{key}[{i}]"), "must be a string"))
        })
        .collect()
}

/// An object of string values, as `env` and `build.env` are.
pub(crate) fn string_map(key: &str, value: &Value) -> Result<Vec<(String, String)>, ConfigError> {
    object(key, value)?
        .iter()
        .map(|(name, v)| {
            v.as_str()
                .map(|s| (name.clone(), s.to_owned()))
                .ok_or_else(|| invalid(&format!("{key}.{name}"), "must be a string"))
        })
        .collect()
}
