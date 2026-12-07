//! Whether a JSON value is what a schema of the OpenAPI document says (decision 0110): the part of JSON Schema the
//! document's schemas use (`$ref`, `type`, `properties`, `required`, `additionalProperties`, `items`, `enum`,
//! `const`, `oneOf`, `anyOf`, `allOf`), and no more. An object may hold only the fields its schema names, so a field
//! the API sends that the document leaves out is found.

use std::collections::BTreeSet;

use serde_json::Value;

/// Whether `value` is what `schema` says, its references read from `document`.
pub(crate) fn fits(document: &Value, schema: &Value, value: &Value) -> Result<(), String> {
    check(document, schema, value, "$", true)
}

fn check(document: &Value, schema: &Value, value: &Value, at: &str, strict: bool) -> Result<(), String> {
    let schema = resolve(document, schema)?;
    if let Some(all) = schema.get("allOf").and_then(Value::as_array) {
        for part in all {
            check(document, part, value, at, false)?;
        }
        if strict {
            let mut named = BTreeSet::new();
            for part in all {
                names(document, part, &mut named);
            }
            only_named(value, &named, at)?;
        }
    }
    if let Some(choices) = schema.get("oneOf").and_then(Value::as_array) {
        let fitting =
            choices.iter().filter(|choice| check(document, choice, value, at, strict).is_ok()).count();
        if fitting != 1 {
            let why = choices.iter().find_map(|choice| check(document, choice, value, at, strict).err());
            return Err(format!(
                "{at}: fits {fitting} of the {} shapes it may take, not one{}",
                choices.len(),
                why.map(|why| format!(" (one says: {why})")).unwrap_or_default()
            ));
        }
    }
    if let Some(choices) = schema.get("anyOf").and_then(Value::as_array)
        && !choices.iter().any(|choice| check(document, choice, value, at, strict).is_ok())
    {
        return Err(format!("{at}: fits none of the {} shapes it may take", choices.len()));
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array)
        && !choices.contains(value)
    {
        return Err(format!("{at}: {value} is none of {}", Value::Array(choices.clone())));
    }
    if let Some(constant) = schema.get("const")
        && constant != value
    {
        return Err(format!("{at}: {value} is not {constant}"));
    }
    if let Some(kinds) = schema.get("type") {
        let kinds: Vec<&str> = match kinds {
            Value::String(kind) => vec![kind.as_str()],
            Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        if !kinds.iter().any(|kind| is(value, kind)) {
            return Err(format!("{at}: {value} is not {}", kinds.join(" or ")));
        }
    }
    match value {
        Value::Object(fields) => object(document, schema, fields, at, strict),
        Value::Array(items) => match schema.get("items") {
            Some(item) => {
                for (i, value) in items.iter().enumerate() {
                    check(document, item, value, &format!("{at}[{i}]"), true)?;
                }
                Ok(())
            }
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

fn object(
    document: &Value,
    schema: &Value,
    fields: &serde_json::Map<String, Value>,
    at: &str,
    strict: bool,
) -> Result<(), String> {
    let properties = schema.get("properties").and_then(Value::as_object);
    for name in
        schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
    {
        if !fields.contains_key(name) {
            return Err(format!("{at}: `{name}` is missing"));
        }
    }
    let others = schema.get("additionalProperties");
    for (name, value) in fields {
        let here = format!("{at}.{name}");
        match (properties.and_then(|properties| properties.get(name)), others) {
            (Some(property), _) => check(document, property, value, &here, true)?,
            (None, Some(other)) if other.is_object() => check(document, other, value, &here, true)?,
            (None, Some(Value::Bool(true))) => {}
            (None, _) if strict && (properties.is_some() || others.is_some()) => {
                return Err(format!("{at}: `{name}` is a field the document does not name"));
            }
            (None, _) => {}
        }
    }
    Ok(())
}

/// The fields a schema names, through its references and every shape it may take.
fn names(document: &Value, schema: &Value, out: &mut BTreeSet<String>) {
    let Ok(schema) = resolve(document, schema) else { return };
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        out.extend(properties.keys().cloned());
    }
    for key in ["allOf", "oneOf", "anyOf"] {
        for part in schema.get(key).and_then(Value::as_array).into_iter().flatten() {
            names(document, part, out);
        }
    }
}

fn only_named(value: &Value, named: &BTreeSet<String>, at: &str) -> Result<(), String> {
    match value.as_object().and_then(|fields| fields.keys().find(|name| !named.contains(*name))) {
        Some(name) => Err(format!("{at}: `{name}` is a field the document does not name")),
        None => Ok(()),
    }
}

/// The schema `schema` refers to, followed to the end (`#/components/schemas/<name>`).
fn resolve<'a>(document: &'a Value, schema: &'a Value) -> Result<&'a Value, String> {
    let mut schema = schema;
    for _ in 0..16 {
        let Some(reference) = schema.get("$ref").and_then(Value::as_str) else { return Ok(schema) };
        let pointer =
            reference.strip_prefix('#').ok_or_else(|| format!("{reference}: not in the document"))?;
        schema = document.pointer(pointer).ok_or_else(|| format!("{reference}: no such schema"))?;
    }
    Err("a reference that refers to itself".into())
}

fn is(value: &Value, kind: &str) -> bool {
    match kind {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => false,
    }
}
