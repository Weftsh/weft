//! A build output route's `transforms` (decision 0149), read as Vercel's schema writes them: what the route does to the
//! request's headers, its query and the path its function is given, and to the response's headers. A transform Weft
//! cannot read is left out with a warning, and the route followed without it; the deploy goes on.

use serde_json::{Map, Value};
use weft_domain::{DeploySpec, KeyTest, Transform, TransformKey, TransformOp, TransformScope};

use crate::build_output::FILE;

/// The transforms of the route at `at`, each one Weft can read.
pub(crate) fn transforms(spec: &mut DeploySpec, at: &str, value: &Value) -> Vec<Transform> {
    let Some(items) = value.as_array() else {
        spec.warn(FILE, &format!("{at}.transforms"), "not a list: the route is followed without it");
        return Vec::new();
    };
    let mut read = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let at = format!("{at}.transforms[{i}]");
        match transform(item) {
            Ok(mut transform) => {
                transform.env = crate::route_env::said(spec, FILE, &at, std::mem::take(&mut transform.env));
                read.push(transform);
            }
            Err(why) => spec.warn(FILE, &at, &format!("left out: {why}")),
        }
    }
    read
}

fn transform(item: &Value) -> Result<Transform, String> {
    let item = item.as_object().ok_or("not an object")?;
    let scope = match item.get("type").and_then(Value::as_str) {
        Some("request.headers") => TransformScope::RequestHeaders,
        Some("request.query") => TransformScope::RequestQuery,
        Some("response.headers") => TransformScope::ResponseHeaders,
        Some("request.path") => TransformScope::RequestPath,
        _ => {
            return Err(
                "its type is not one of request.headers, request.query, response.headers or request.path"
                    .into(),
            );
        }
    };
    let op = match item.get("op").and_then(Value::as_str) {
        Some("set") => TransformOp::Set,
        Some("append") => TransformOp::Append,
        Some("delete") => TransformOp::Delete,
        _ => return Err("its op is not one of set, append or delete".into()),
    };
    let env = crate::route_env::names(item.get("env")).map_err(|why| format!("its env is {why}"))?;
    let args = args(item.get("args"))?;
    if op != TransformOp::Delete && args.is_empty() {
        return Err("it sets or appends with no args".into());
    }
    // ast-grep-ignore: json-as-unwrap-or — vercel.json transform fallback defaults false when omitted or wrong
    let fallback = item.get("fallback").and_then(Value::as_bool).unwrap_or(false);
    if scope == TransformScope::RequestPath {
        if op != TransformOp::Set {
            return Err("a request's path can only be set".into());
        }
        return Ok(Transform { env, scope, op, key: None, args, fallback });
    }
    let target = item.get("target").and_then(Value::as_object).ok_or("it has no target")?;
    let key = key(target.get("key"), scope != TransformScope::RequestQuery)?;
    Ok(Transform { env, scope, op, key: Some(key), args, fallback })
}

/// `args`: one string, or a list of them.
fn args(value: Option<&Value>) -> Result<Vec<String>, String> {
    match value {
        None => Ok(Vec::new()),
        Some(Value::String(arg)) => Ok(vec![arg.clone()]),
        Some(Value::Array(args)) => args
            .iter()
            .map(|arg| arg.as_str().map(str::to_owned).ok_or_else(|| "an arg is not a string".into()))
            .collect(),
        Some(_) => Err("its args are neither a string nor a list of them".into()),
    }
}

/// `target.key`: a name, or tests of every key there. A header's name is letters, digits, `-` and `_`.
fn key(value: Option<&Value>, header: bool) -> Result<TransformKey, String> {
    match value {
        Some(Value::String(name)) if header && !header_name(name) => {
            Err(format!("`{name}` is not a header's name"))
        }
        Some(Value::String(name)) if name.is_empty() => Err("its key is empty".into()),
        Some(Value::String(name)) => Ok(TransformKey::Named(name.clone())),
        Some(Value::Object(tests)) if !tests.is_empty() => match key_tests(tests, "key")? {
            (_, Some(_)) => {
                Err("a key matched by a regular expression, which Vercel does not take for transforms".into())
            }
            (tests, None) => Ok(TransformKey::Where(tests)),
        },
        _ => Err("its target has no key".into()),
    }
}

/// What is said of a test of a key or a value that is none of Vercel's, before its name.
pub(crate) const UNKNOWN_TEST: &str = "has a test Vercel does not name";

fn header_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Vercel's tests of a key (or of a condition's value, `what`): each one Weft reads, and the pattern `re` names.
pub(crate) fn key_tests(
    tests: &Map<String, Value>,
    what: &str,
) -> Result<(Vec<KeyTest>, Option<String>), String> {
    let text = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    };
    let list = |value: &Value| {
        value.as_array().and_then(|items| items.iter().map(|item| item.as_str().map(str::to_owned)).collect())
    };
    let number = |value: &Value| value.as_number().map(ToString::to_string);
    let pattern = match tests.get("re") {
        None => None,
        Some(Value::String(pattern)) => Some(pattern.clone()),
        Some(_) => return Err(format!("its {what}'s `re` is not of the kind that test takes")),
    };
    let tests = tests
        .iter()
        .filter(|(name, _)| *name != "re")
        .map(|(name, value)| {
            let test = match name.as_str() {
                "eq" => text(value).map(KeyTest::Eq),
                "neq" => text(value).map(KeyTest::Neq),
                "inc" => list(value).map(KeyTest::In),
                "ninc" => list(value).map(KeyTest::NotIn),
                "pre" => value.as_str().map(|v| KeyTest::Prefix(v.to_owned())),
                "suf" => value.as_str().map(|v| KeyTest::Suffix(v.to_owned())),
                "gt" => number(value).map(KeyTest::Above),
                "gte" => number(value).map(KeyTest::AtLeast),
                "lt" => number(value).map(KeyTest::Below),
                "lte" => number(value).map(KeyTest::AtMost),
                other => return Err(format!("its {what} {UNKNOWN_TEST}, `{other}`")),
            };
            test.ok_or_else(|| format!("its {what}'s `{name}` is not of the kind that test takes"))
        })
        .collect::<Result<_, _>>()?;
    Ok((tests, pattern))
}

#[cfg(test)]
#[path = "transforms_tests.rs"]
mod tests;
