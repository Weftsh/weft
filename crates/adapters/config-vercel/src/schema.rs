//! The part of JSON Schema that platform.json's schema is written in, checked here before a document is read
//! (decision 0061): types, the keys an object takes, required keys, items, enums, minimums and `$ref`s. A keyword
//! this checker does not know fails a test, so the schema cannot promise anything a deploy does not hold to.

use serde_json::{Map, Value};

/// Every keyword the checker reads; the rest of these only describe. A test holds the schema to this list.
#[cfg(test)]
pub(crate) const KEYWORDS: [&str; 14] = [
    "type",
    "properties",
    "additionalProperties",
    "required",
    "items",
    "enum",
    "minimum",
    "minLength",
    "$ref",
    "$defs",
    "$schema",
    "$id",
    "title",
    "description",
];

/// Whether `value` holds to `root`, a schema in that part of JSON Schema; the first place it does not, as
/// "`path` problem", when it does not.
pub(crate) fn check(root: &Value, value: &Value) -> Result<(), String> {
    check_at(root, root, value, "")
}

fn check_at(root: &Value, schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let schema = resolve(root, schema);
    let named = if at.is_empty() { "(top level)" } else { at };
    if let Some(kinds) = schema.get("type") {
        let kinds: Vec<&str> = match kinds {
            Value::String(kind) => vec![kind.as_str()],
            Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !kinds.iter().any(|kind| is(value, kind)) {
            let said: Vec<&str> = kinds.iter().map(|kind| say(kind)).collect();
            return Err(format!("`{named}` must be {}", said.join(" or ")));
        }
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        let said: Vec<String> = allowed.iter().map(Value::to_string).collect();
        return Err(format!("`{named}` must be one of {}", said.join(", ")));
    }
    match value {
        Value::Object(keys) => check_object(root, schema, keys, at),
        Value::Array(items) => match schema.get("items") {
            Some(item) => items
                .iter()
                .enumerate()
                .try_for_each(|(i, v)| check_at(root, item, v, &format!("{named}[{i}]"))),
            None => Ok(()),
        },
        Value::Number(number) => match schema.get("minimum").and_then(Value::as_f64) {
            Some(least) if number.as_f64().is_some_and(|n| n < least) => {
                Err(format!("`{named}` must be at least {least}"))
            }
            _ => Ok(()),
        },
        Value::String(text) => match schema.get("minLength").and_then(Value::as_u64) {
            Some(least) if u64::try_from(text.chars().count()).unwrap_or(u64::MAX) < least => {
                Err(format!("`{named}` must not be empty"))
            }
            _ => Ok(()),
        },
        Value::Bool(_) | Value::Null => Ok(()),
    }
}

fn check_object(root: &Value, schema: &Value, keys: &Map<String, Value>, at: &str) -> Result<(), String> {
    let path = |key: &str| if at.is_empty() { key.to_owned() } else { format!("{at}.{key}") };
    let properties = schema.get("properties").and_then(Value::as_object);
    for (key, value) in keys {
        if let Some(property) = properties.and_then(|properties| properties.get(key)) {
            check_at(root, property, value, &path(key))?;
            continue;
        }
        match schema.get("additionalProperties") {
            Some(Value::Bool(false)) => return Err(format!("`{}` is not a key Weft knows", path(key))),
            Some(other @ Value::Object(_)) => check_at(root, other, value, &path(key))?,
            _ => {}
        }
    }
    // After the keys it has, so a misspelt key is named rather than the one it was meant to be.
    for key in
        schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
    {
        if !keys.contains_key(key) {
            return Err(format!("`{}` is required", path(key)));
        }
    }
    Ok(())
}

/// The schema a `$ref` (`#/$defs/<name>`) points at, or `schema` itself.
fn resolve<'a>(root: &'a Value, schema: &'a Value) -> &'a Value {
    let target = schema.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix("#/$defs/"));
    target.and_then(|name| root.get("$defs").and_then(|defs| defs.get(name))).unwrap_or(schema)
}

fn is(value: &Value, kind: &str) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_u64() || value.is_i64(),
        "number" => value.is_number(),
        "null" => value.is_null(),
        _ => false,
    }
}

/// A JSON type as the reader's own messages say it.
fn say(kind: &str) -> &str {
    match kind {
        "object" => "an object",
        "array" => "a list",
        "string" => "a string",
        "boolean" => "true or false",
        "integer" => "a whole number",
        "number" => "a number",
        other => other,
    }
}
