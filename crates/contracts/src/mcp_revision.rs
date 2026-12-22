//! Which revision of MCP a message is written to, and what the newest, 2026-07-28, asks of every message. It has no
//! handshake: each request says in its `_meta` which version it speaks and what its client can do, and over HTTP its
//! headers say so again. A client that says neither is one of before, and is answered as it always was, to the byte.

use serde_json::{Map, Value, json};

use crate::mcp::PROTOCOL_VERSIONS;

/// The newest revision served.
pub const NEWEST: &str = "2026-07-28";

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";
pub(crate) const TASKS: &str = "io.modelcontextprotocol/tasks";

pub(crate) const INVALID_PARAMS: i64 = -32602;
const METHOD_NOT_FOUND: i64 = -32601;
const HEADER_MISMATCH: i64 = -32020;
const MISSING_CAPABILITY: i64 = -32021;
const UNSUPPORTED_VERSION: i64 = -32022;

/// How long a client may keep a list or a page before it asks again: they change with a release alone.
const FRESH_FOR_MS: u64 = 300_000;

/// What a request over HTTP says of itself beside its body: `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Headers<'a> {
    pub version: Option<&'a str>,
    pub method: Option<&'a str>,
    pub name: Option<&'a str>,
}

impl Headers<'_> {
    /// Whether they name a version no revision served here has.
    #[must_use]
    pub fn name_no_version_served(&self) -> bool {
        self.version.is_some_and(|version| version != NEWEST && !older(version))
    }
}

/// What a client said it can do, in the request itself: nothing it said before counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// It can put a form before the person who uses it, and send back what they answer.
    pub form: bool,
    /// It can ask that person to open a page.
    pub url: bool,
    /// It takes a task in place of an answer, and asks after it.
    pub tasks: bool,
}

impl Capabilities {
    fn read(said: &Map<String, Value>) -> Self {
        let asks = said.get("elicitation").and_then(Value::as_object);
        let mode = |name: &str| asks.is_some_and(|asks| asks.get(name).is_some_and(Value::is_object));
        Self {
            // `elicitation: {}` is a client that knows forms alone, as before there were two ways to ask.
            form: mode("form") || asks.is_some_and(Map::is_empty),
            url: mode("url"),
            tasks: said.get("extensions").and_then(|e| e.get(TASKS)).is_some_and(Value::is_object),
        }
    }
}

/// Whose rules a message is answered by.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Revision {
    /// A revision with `initialize`: 2025-11-25 and before.
    Older,
    Newest(Capabilities),
}

/// A request refused before anything is done for it: what it is answered, and the status that goes with it over HTTP.
#[derive(Debug, PartialEq)]
pub struct Refused {
    pub answer: Value,
    pub status: u16,
}

impl Refused {
    fn of(id: &Value, status: u16, code: i64, why: &str, data: Option<Value>) -> Self {
        let mut error = json!({ "code": code, "message": why });
        if let (Some(data), Some(error)) = (data, error.as_object_mut()) {
            error.insert("data".to_owned(), data);
        }
        Self { answer: json!({ "jsonrpc": "2.0", "id": id, "error": error }), status }
    }

    /// The request is not one: 400.
    pub(crate) fn malformed(id: &Value, code: i64, why: &str) -> Self {
        Self::of(id, 400, code, why, None)
    }

    /// What it asks is not there: said in an answer like any other, as the request itself was sound.
    pub(crate) fn params(id: &Value, why: &str) -> Self {
        Self::of(id, 200, INVALID_PARAMS, why, None)
    }

    pub(crate) fn no_such_method(id: &Value, method: &str) -> Self {
        Self::of(id, 404, METHOD_NOT_FOUND, &format!("method not found: {method}"), None)
    }

    /// `extension` is what the client would have had to say it can do.
    pub(crate) fn needs_extension(id: &Value, extension: &str) -> Self {
        let mut extensions = Map::new();
        extensions.insert(extension.to_owned(), json!({}));
        let data = json!({ "requiredCapabilities": { "extensions": extensions } });
        Self::of(id, 400, MISSING_CAPABILITY, "missing required client capability", Some(data))
    }
}

fn older(version: &str) -> bool {
    PROTOCOL_VERSIONS.contains(&version)
}

fn meta(request: &Value) -> Option<&Value> {
    request.pointer("/params/_meta")
}

/// Whether the request itself names a version, as only the newest revision's do.
pub(crate) fn names_a_version(request: &Value) -> bool {
    meta(request).is_some_and(|meta| meta.get(VERSION_KEY).is_some())
}

/// Every version served, the newest first.
pub(crate) fn versions() -> Vec<&'static str> {
    std::iter::once(NEWEST).chain(PROTOCOL_VERSIONS.into_iter().rev()).collect()
}

/// Whose rules `request` is answered by, and what is wrong with it where those are the newest's. `headers` are `None`
/// where there are none to check, over stdin.
pub(crate) fn of(id: &Value, request: &Value, headers: Option<&Headers<'_>>) -> Result<Revision, Refused> {
    let method = request.get("method").and_then(Value::as_str);
    let named = meta(request).and_then(|meta| meta.get(VERSION_KEY));
    let header = headers.and_then(|headers| headers.version);
    let named_older = named.and_then(Value::as_str).is_some_and(older);
    let newest =
        header == Some(NEWEST) || (!named_older && (named.is_some() || method == Some("server/discover")));
    if !newest {
        return Ok(Revision::Older);
    }
    let Some(version) = named.and_then(Value::as_str) else {
        let why = format!("`params._meta` must say `{VERSION_KEY}`, such as {NEWEST}");
        return Err(Refused::malformed(id, INVALID_PARAMS, &why));
    };
    if headers.is_some() && header != Some(version) {
        return Err(mismatch(id, "MCP-Protocol-Version", version));
    }
    if version != NEWEST {
        let data = json!({ "supported": versions(), "requested": version });
        return Err(Refused::of(id, 400, UNSUPPORTED_VERSION, "unsupported protocol version", Some(data)));
    }
    let Some(said) = meta(request).and_then(|meta| meta.get(CAPABILITIES_KEY)).and_then(Value::as_object)
    else {
        let why = format!(
            "`params._meta` must say `{CAPABILITIES_KEY}`, an object, empty for a client that has none"
        );
        return Err(Refused::malformed(id, INVALID_PARAMS, &why));
    };
    if let Some(headers) = headers {
        same_in_headers(id, method.unwrap_or_default(), request, headers)?;
    }
    Ok(Revision::Newest(Capabilities::read(said)))
}

/// Holds `Mcp-Method` and `Mcp-Name` to the body: what stands in front of this server (a proxy, a gateway's rules) may
/// have read them alone, and must not have been told of one call while another is made.
fn same_in_headers(id: &Value, method: &str, request: &Value, headers: &Headers<'_>) -> Result<(), Refused> {
    if headers.method != Some(method) {
        return Err(mismatch(id, "Mcp-Method", method));
    }
    let (field, required) = match method {
        "tools/call" => ("name", true),
        "resources/read" => ("uri", true),
        "tasks/get" | "tasks/update" | "tasks/cancel" => ("taskId", false),
        _ => return Ok(()),
    };
    let named = request.get("params").and_then(|params| params.get(field)).and_then(Value::as_str);
    match (headers.name, named) {
        (None, _) if !required => Ok(()),
        // One the body leaves out is refused for that, further in.
        (_, None) => Ok(()),
        (Some(said), Some(named)) if decoded(said).as_deref() == Some(named) => Ok(()),
        (_, Some(named)) => Err(mismatch(id, "Mcp-Name", named)),
    }
}

fn mismatch(id: &Value, header: &str, body: &str) -> Refused {
    // Enough of what they sent to know it by: nobody is asked to agree to this.
    let body: String = body.chars().take(200).collect();
    let why = format!(
        "header mismatch: `{header}` must be there and say what the body does, {}",
        crate::mcp_words::quoted(&body)
    );
    Refused::malformed(id, HEADER_MISMATCH, &why)
}

/// A header's value as its client meant it: `=?base64?...?=` around one no header could carry as it is.
fn decoded(value: &str) -> Option<String> {
    let Some(inner) = value.strip_prefix("=?base64?").and_then(|rest| rest.strip_suffix("?=")) else {
        return Some(value.to_owned());
    };
    let inner = inner.trim_end_matches('=').replace('+', "-").replace('/', "_");
    String::from_utf8(weft_domain::base64url::decode(&inner)?).ok()
}

/// `result` as the newest revision has every result: said to be whole, and by whom.
pub(crate) fn complete(result: Value) -> Value {
    marked(result, "complete")
}

pub(crate) fn marked(mut result: Value, kind: &str) -> Value {
    if let Some(fields) = result.as_object_mut() {
        fields.insert("resultType".to_owned(), Value::from(kind));
        let server = json!({ "name": "weft", "version": crate::VERSION });
        let meta = fields.entry("_meta").or_insert_with(|| json!({}));
        if let Some(meta) = meta.as_object_mut() {
            meta.insert(SERVER_KEY.to_owned(), server);
        }
    }
    result
}

/// A whole result that is the same for every client, and for as long as this release runs.
pub(crate) fn for_everyone(result: Value) -> Value {
    kept_by(result, "public")
}

/// One that goes by whose token asked, and is the same for them as long.
pub(crate) fn for_its_caller(result: Value) -> Value {
    kept_by(result, "private")
}

fn kept_by(mut result: Value, whom: &str) -> Value {
    if let Some(fields) = result.as_object_mut() {
        fields.insert("ttlMs".to_owned(), Value::from(FRESH_FOR_MS));
        fields.insert("cacheScope".to_owned(), Value::from(whom));
    }
    complete(result)
}

#[cfg(test)]
#[path = "mcp_revision_tests.rs"]
mod tests;
