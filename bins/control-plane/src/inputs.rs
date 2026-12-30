//! What a request says for each input of the operation it asks for, read once, before anything judges it (decision
//! 0030). The check on a token's scope and the handler behind it read the same request, so whatever one could take
//! otherwise than the other is refused here, for every caller: a field or a query parameter the operation does not
//! have, one sent where it is not read, one said twice, a body that is no JSON object (serde fills a struct from a
//! list as well, where no field can be found by its name), and a path whose escapes stand for nothing. What is left
//! has one reading, which the check is given.

use std::collections::BTreeMap;

use axum::body::Body;
use axum::extract::{FromRequestParts, MatchedPath, Query, RawPathParams, Request};
use axum::http::Uri;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::{Map, Value};
use weft_contracts::{ErrorCode, Operation, operation_at};

use crate::audit::AlsoNamed;
use crate::http::Failure;

/// The most of a body read: what axum gives a handler unless its route says otherwise, and none here does.
const LONGEST_BODY: usize = 2 << 20;

/// What a request says for each input it names, whether its path, its query or its body names it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Inputs(BTreeMap<String, Value>);

/// What a request says for one input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Said<'a> {
    /// Nothing, or an empty text, which the API reads as nothing.
    LeftOut,
    Text(&'a str),
    /// Something that is no text: nothing may be let through on it.
    Unreadable,
}

impl Inputs {
    pub(crate) fn said(&self, input: &str) -> Said<'_> {
        match self.0.get(input) {
            None | Some(Value::Null) => Said::LeftOut,
            Some(Value::String(text)) if text.is_empty() => Said::LeftOut,
            Some(Value::String(text)) => Said::Text(text),
            Some(_) => Said::Unreadable,
        }
    }

    /// The text of an input, when it says one.
    pub(crate) fn text(&self, input: &str) -> Option<&str> {
        match self.said(input) {
            Said::Text(text) => Some(text),
            Said::LeftOut | Said::Unreadable => None,
        }
    }
}

impl<K: Into<String>, V: Into<Value>> FromIterator<(K, V)> for Inputs {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(said: I) -> Self {
        Self(said.into_iter().map(|(name, value)| (name.into(), value.into())).collect())
    }
}

/// Reads what the request says for its operation's inputs and hands it on as `Inputs`. A route that is no operation
/// of the contract's (a folder's archive, decision 0096) passes unread, with the names in its path alone.
pub(crate) async fn read_inputs(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let operation = request
        .extensions()
        .get::<MatchedPath>()
        .and_then(|path| operation_at(method.as_str(), path.as_str()));
    let (mut parts, body) = request.into_parts();
    if !escapes_read(parts.uri.path()) {
        return refused(
            "the request's path cannot be read: a `%` in it is not two hex digits of UTF-8".to_owned(),
        );
    }
    let params = match RawPathParams::from_request_parts(&mut parts, &()).await {
        Ok(params) => params,
        Err(rejection) => return refused(rejection.body_text()),
    };
    let mut inputs: Inputs = params.iter().collect();
    let Some(op) = operation else {
        parts.extensions.insert(inputs);
        return next.run(Request::from_parts(parts, body)).await;
    };
    let Ok(bytes) = axum::body::to_bytes(body, LONGEST_BODY).await else {
        return refused("the request is too large".to_owned());
    };
    match said_in_query(op, &parts.uri).and_then(|query| Ok((query, said_in_body(op, &bytes)?))) {
        Ok((query, body)) => inputs.0.extend(query.into_iter().chain(body)),
        Err(why) => return refused(why),
    }
    let also = projects_beside(op, &inputs);
    parts.extensions.insert(inputs);
    let mut response = next.run(Request::from_parts(parts, Body::from(bytes))).await;
    // Only a request that succeeded: its handler found each project it named, so what is logged is a project's name.
    if response.status().is_success()
        && let Some(also) = also
    {
        response.extensions_mut().insert(also);
    }
    response
}

/// The projects a request names beside its path's, for the activity log (`from blog`).
fn projects_beside(op: &Operation, inputs: &Inputs) -> Option<AlsoNamed> {
    let named: Vec<String> = op
        .inputs
        .iter()
        .filter(|input| input.names_a_project() && !op.in_path(input.name))
        .filter_map(|input| Some(format!("{} {}", input.name, inputs.text(input.name)?)))
        .collect();
    (!named.is_empty()).then(|| AlsoNamed(named.join(", ")))
}

/// Whether every `%` in a path stands before two hex digits. One that does not is taken as it is written by what
/// decodes the path's names here, and is an error to a browser that reads them in the activity log.
fn escapes_read(path: &str) -> bool {
    let is_hex = |two: &[u8]| two.iter().all(u8::is_ascii_hexdigit);
    path.split('%').skip(1).all(|after| after.as_bytes().get(..2).is_some_and(is_hex))
}

fn refused(why: String) -> Response {
    Failure::new(ErrorCode::InvalidInput, why).into_response()
}

/// What the query string says, every name in it one the operation takes there, and once.
pub(crate) fn said_in_query(op: &Operation, uri: &Uri) -> Result<Map<String, Value>, String> {
    let Ok(Query(pairs)) = Query::<Vec<(String, String)>>::try_from_uri(uri) else {
        return Err("the request's query string cannot be read".to_owned());
    };
    once_each(op, pairs.into_iter().map(|(name, value)| (name, Value::String(value))), Place::Query)
}

/// What the body says: nothing when it is empty, else a JSON object, every name in it one the operation takes there.
fn said_in_body(op: &Operation, bytes: &[u8]) -> Result<Map<String, Value>, String> {
    if bytes.is_empty() {
        return Ok(Map::new());
    }
    let Fields(fields) = serde_json::from_slice(bytes).map_err(|error| match error.classify() {
        serde_json::error::Category::Data => "the request's body is not a JSON object".to_owned(),
        _ => format!("the request's body is not JSON: {error}"),
    })?;
    once_each(op, fields, Place::Body)
}

/// Each name with what it says, every one an input the operation takes there, and once.
fn once_each(
    op: &Operation,
    fields: impl IntoIterator<Item = (String, Value)>,
    place: Place,
) -> Result<Map<String, Value>, String> {
    let mut said = Map::new();
    for (name, value) in fields {
        takes(op, &name, place)?;
        if said.contains_key(&name) {
            return Err(format!("`{name}` is given twice"));
        }
        said.insert(name, value);
    }
    Ok(said)
}

/// A JSON object's fields as they were written, one said twice kept twice: a `Value` keeps the last without a word.
struct Fields(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct AsWritten;
        impl<'de> Visitor<'de> for AsWritten {
            type Value = Fields;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Fields, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = object.next_entry()? {
                    fields.push(field);
                }
                Ok(Fields(fields))
            }
        }
        from.deserialize_any(AsWritten)
    }
}

/// Where a request says an input its path does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Query,
    Body,
}

/// Whether the operation reads `name` there: a name it reads nowhere, or somewhere else, would be passed over in
/// silence, a `dry_run` in the wrong place among them.
fn takes(op: &Operation, name: &str, place: Place) -> Result<(), String> {
    let read_in = if op.uses_query() { Place::Query } else { Place::Body };
    let outside_path = || op.inputs.iter().filter(|input| !op.in_path(input.name)).map(|input| input.name);
    if op.in_path(name) {
        return Err(format!("`{name}` is in the request's path: say it there alone"));
    }
    if !outside_path().any(|input| input == name) {
        let known: Vec<_> = outside_path().map(|input| format!("`{input}`")).collect();
        let known = if known.is_empty() { "nothing".to_owned() } else { known.join(", ") };
        return Err(format!("{} does not take `{name}`: beside its path it takes {known}", op.id));
    }
    match (read_in == place, read_in) {
        (true, _) => Ok(()),
        (false, Place::Query) => Err(format!("{} reads `{name}` in its query string, not in a body", op.id)),
        (false, Place::Body) => {
            Err(format!("{} reads `{name}` in its JSON body, not in a query string", op.id))
        }
    }
}

#[cfg(test)]
#[path = "inputs_tests.rs"]
mod tests;
