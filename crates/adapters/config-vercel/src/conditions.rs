//! A build output route's `has` and `missing` (decision 0150), read as Vercel's schema writes them: the host, a
//! header, a cookie or a query parameter the request must hold, or must not, with the value it must have. A route
//! with a condition Weft cannot read is left out with a warning, as following it without the condition would send
//! requests it was never meant for; a route naming middleware is kept, its middleware run without the condition, so
//! the middleware is never stepped around.

use serde_json::Value;
use weft_domain::{ConditionField, ConditionValue, OutputCondition};

/// The conditions in `value` (a route's `has` or `missing`) that can be read, and which cannot (`[i]`, or nothing
/// when the list itself cannot) and why.
pub(crate) fn conditions(value: &Value) -> (Vec<OutputCondition>, Vec<(String, String)>) {
    let Some(items) = value.as_array() else {
        return (Vec::new(), vec![(String::new(), "not a list".to_owned())]);
    };
    let (mut read, mut unread) = (Vec::new(), Vec::new());
    for (i, item) in items.iter().enumerate() {
        match condition(item) {
            Ok(condition) => read.push(condition),
            Err(why) => unread.push((format!("[{i}]"), why)),
        }
    }
    (read, unread)
}

pub(crate) fn condition(item: &Value) -> Result<OutputCondition, String> {
    let item = item.as_object().ok_or("not an object")?;
    let field = match item.get("type").and_then(Value::as_str) {
        Some("host") => ConditionField::Host,
        Some("header") => ConditionField::Header,
        Some("cookie") => ConditionField::Cookie,
        Some("query") => ConditionField::Query,
        _ => return Err("its type is not one of host, header, cookie or query".into()),
    };
    let value = match item.get("value") {
        None => None,
        Some(Value::String(pattern)) => Some(ConditionValue::Pattern(pattern.clone())),
        Some(Value::Object(tests)) if !tests.is_empty() => {
            let (tests, pattern) = crate::transforms::key_tests(tests, "value")?;
            Some(ConditionValue::Where { tests, pattern })
        }
        Some(_) => return Err("its value is neither a pattern nor tests".into()),
    };
    if field == ConditionField::Host {
        return match value {
            Some(value) => Ok(OutputCondition { field, key: None, value: Some(value) }),
            None => Err("it names the host with no value".into()),
        };
    }
    match item.get("key").and_then(Value::as_str) {
        Some(key) if !key.is_empty() => Ok(OutputCondition { field, key: Some(key.to_owned()), value }),
        _ => Err("it has no key".into()),
    }
}

#[cfg(test)]
#[path = "conditions_tests.rs"]
mod tests;
