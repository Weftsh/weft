//! `rewrites`, `redirects` and `headers`.

use serde_json::Value;
use weft_domain::{
    ConditionField, ConditionValue, Conditions, DeploySpec, HeaderRule, Redirect, Rewrite, RouteCondition,
};
use weft_ports::ConfigError;

use crate::json::{array, boolean, invalid, number, object, required_string};

pub(crate) fn rewrites(value: &Value) -> Result<Vec<Rewrite>, ConfigError> {
    array("rewrites", value)?
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let key = format!("rewrites[{i}]");
            let rule = object(&key, item)?;
            Ok(Rewrite {
                env: env(&key, rule.get("env"))?,
                source: required_string(&format!("{key}.source"), rule.get("source"))?,
                destination: destination(&format!("{key}.destination"), rule.get("destination"))?,
                when: conditions(&key, rule.get("has"), rule.get("missing"))?,
            })
        })
        .collect()
}

/// Where a rewrite leads: a path on the app, or an `http` or `https` URL. What starts as the rest of an address does, or
/// names another scheme, is neither, and stops the deploy here, though the router reads it as a path all the same.
fn destination(key: &str, value: Option<&Value>) -> Result<String, ConfigError> {
    let text = required_string(key, value)?;
    let scheme =
        text.split_once("://").map(|(scheme, _)| scheme).filter(|scheme| !scheme.contains(['/', '?', '#']));
    let web = |scheme: &str| ["http", "https"].iter().any(|web| scheme.eq_ignore_ascii_case(web));
    // `:name` begins with what a segment captured; a port is a number.
    let port = text.strip_prefix(':').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    if port
        || text.starts_with(['@', '\\'])
        || scheme.is_some_and(|scheme| !scheme.starts_with(['$', ':']) && !web(scheme))
    {
        return Err(invalid(key, "must be a path on the app (`/api/:path*`) or an `https://` URL"));
    }
    Ok(text)
}

/// A warning for each rewrite whose destination has no slash at its start: read as a path from the app's root, which
/// is what it means on Vercel, whatever folder the visitor's own path is in.
pub(crate) fn rewrites_said(spec: &mut DeploySpec, file: &str) {
    let said = |rule: &Rewrite| {
        let text = rule.destination.as_str();
        let variable =
            text.strip_prefix('$').is_some_and(|rest| rule.env.iter().any(|name| rest.starts_with(name)));
        (!text.starts_with('/') && !text.contains("://") && !variable).then(|| {
            format!(
                "`{text}` has no `/` at its start, so it is read as a path from the app's root: `/{text}`"
            )
        })
    };
    let warnings: Vec<(usize, String)> =
        spec.rewrites.iter().enumerate().filter_map(|(i, rule)| Some((i, said(rule)?))).collect();
    for (i, message) in warnings {
        spec.warn(file, &format!("rewrites[{i}].destination"), &message);
    }
}

pub(crate) fn redirects(value: &Value) -> Result<Vec<Redirect>, ConfigError> {
    array("redirects", value)?
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let key = format!("redirects[{i}]");
            let rule = object(&key, item)?;
            Ok(Redirect {
                env: env(&key, rule.get("env"))?,
                source: required_string(&format!("{key}.source"), rule.get("source"))?,
                destination: required_string(&format!("{key}.destination"), rule.get("destination"))?,
                status: status(&key, rule.get("permanent"), rule.get("statusCode"))?,
                when: conditions(&key, rule.get("has"), rule.get("missing"))?,
            })
        })
        .collect()
}

/// The variables a rule's destination fills (decision 0154): a list of their names, as Vercel's schema says.
fn env(key: &str, value: Option<&Value>) -> Result<Vec<String>, ConfigError> {
    crate::route_env::names(value)
        .map_err(|_| invalid(&format!("{key}.env"), "must be a list of variable names"))
}

/// `statusCode` wins; otherwise `permanent` (default true) means 308 and `false` means 307, as on Vercel.
fn status(key: &str, permanent: Option<&Value>, code: Option<&Value>) -> Result<u16, ConfigError> {
    if let Some(code) = code {
        let code = number(&format!("{key}.statusCode"), code)?;
        return match code {
            301 | 302 | 303 | 307 | 308 => Ok(u16::try_from(code).unwrap_or(308)),
            _ => Err(invalid(&format!("{key}.statusCode"), "must be 301, 302, 303, 307 or 308")),
        };
    }
    let permanent = permanent.map(|p| boolean(&format!("{key}.permanent"), p)).transpose()?.unwrap_or(true);
    Ok(if permanent { 308 } else { 307 })
}

pub(crate) fn headers(value: &Value) -> Result<Vec<HeaderRule>, ConfigError> {
    array("headers", value)?
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let key = format!("headers[{i}]");
            let rule = object(&key, item)?;
            let list = rule.get("headers").ok_or_else(|| invalid(&key, "needs a `headers` list"))?;
            let headers = array(&format!("{key}.headers"), list)?
                .iter()
                .enumerate()
                .map(|(j, pair)| {
                    let at = format!("{key}.headers[{j}]");
                    let pair = object(&at, pair)?;
                    Ok((
                        required_string(&format!("{at}.key"), pair.get("key"))?,
                        required_string(&format!("{at}.value"), pair.get("value"))?,
                    ))
                })
                .collect::<Result<_, ConfigError>>()?;
            Ok(HeaderRule {
                source: required_string(&format!("{key}.source"), rule.get("source"))?,
                headers,
                when: conditions(&key, rule.get("has"), rule.get("missing"))?,
            })
        })
        .collect()
}

fn conditions(key: &str, has: Option<&Value>, missing: Option<&Value>) -> Result<Conditions, ConfigError> {
    Ok(Conditions {
        has: has.map(|v| condition_list(&format!("{key}.has"), v)).transpose()?.unwrap_or_default(),
        missing: missing
            .map(|v| condition_list(&format!("{key}.missing"), v))
            .transpose()?
            .unwrap_or_default(),
    })
}

/// A route's `has` or `missing`, read as a build output's are (decision 0151): a value as a pattern, or as tests (`eq`,
/// `pre`, `gte` and the rest, with `re` a pattern). One that cannot be read fails the deploy, as Vercel's schema does.
fn condition_list(key: &str, value: &Value) -> Result<Vec<RouteCondition>, ConfigError> {
    array(key, value)?
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let at = format!("{key}[{i}]");
            object(&at, item)?;
            let read = crate::conditions::condition(item)
                .map_err(|why| invalid(&at, &format!("cannot be read: {why}")))?;
            let (value, tests) = match read.value {
                None => (None, Vec::new()),
                Some(ConditionValue::Pattern(pattern)) => (Some(pattern), Vec::new()),
                Some(ConditionValue::Where { tests, pattern }) => (pattern, tests),
            };
            let field = match read.field {
                ConditionField::Host => "host",
                ConditionField::Header => "header",
                ConditionField::Cookie => "cookie",
                ConditionField::Query => "query",
            };
            Ok(RouteCondition { field: field.to_owned(), key: read.key, value, tests })
        })
        .collect()
}
