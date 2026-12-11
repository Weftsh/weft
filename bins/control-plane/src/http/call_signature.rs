//! A call to the agent API signed with the key pair its server's agent keeps (decision 0181): the signature read and
//! checked here, before the server the call acts as is admitted, which binds the key it names or holds it to the one
//! bound (`agent_caller`).

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::AUTHORIZATION;
use axum::response::{IntoResponse, Response};
use weft_adapter_crypto::{Ed25519Check, sha256_hex};
use weft_contracts::ErrorCode;
use weft_domain::call_key::{Call, CallSignature, KEY_HEADER, SIGNATURE_HEADER};
use weft_ports::SignatureCheck;

use super::failure::Failure;

/// The most a call's body may hold, as for any JSON body (axum's default), read whole before the call is checked.
const BODY_LIMIT: usize = 2 * 1024 * 1024;

/// What a call says of itself before its body is read.
struct Head {
    key: String,
    signed: CallSignature,
    method: String,
    path: String,
    authorization: String,
}

/// The public key `request` is signed with (`None`: unsigned), with the request as it came, its body read whole; or
/// the answer refusing it: a signature half sent, unreadable, made too long ago or too far ahead of `now_ms`, or not
/// matching the call.
pub(super) async fn presented(request: Request, now_ms: u64) -> Result<(Request, Option<String>), Response> {
    let Some(head) = head(&request)? else { return Ok((request, None)) };
    if !head.signed.fresh(now_ms) {
        return Err(refused(format!(
            "this call was signed at {} ms, more than five minutes from the control plane's clock ({now_ms} ms): the \
             agent takes the control plane's time from this answer and signs its next call with it",
            head.signed.at_ms
        )));
    }
    let (parts, body) = request.into_parts();
    let Ok(body) = axum::body::to_bytes(body, BODY_LIMIT).await else {
        let said = format!("a call to the agent API carries at most {BODY_LIMIT} bytes");
        return Err(Failure::new(ErrorCode::InvalidInput, said).into_response());
    };
    let body_sha256 = sha256_hex(&body);
    let call = Call {
        method: &head.method,
        path: &head.path,
        at_ms: head.signed.at_ms,
        body_sha256: &body_sha256,
        authorization: &head.authorization,
    };
    if !Ed25519Check.verify(&head.key, &call.message(), &head.signed.signature) {
        return Err(refused(format!(
            "this call's signature does not match the call and the key in {KEY_HEADER}: it was changed on the way, or \
             signed by someone else"
        )));
    }
    Ok((Request::from_parts(parts, Body::from(body)), Some(head.key)))
}

/// The key, signature and what was signed besides the body, when the call names a key and a signature.
fn head(request: &Request) -> Result<Option<Head>, Response> {
    let headers = request.headers();
    let text = |name| headers.get(name).map(|value| value.to_str().map(str::to_owned));
    let (key, signed) = match (text(KEY_HEADER), text(SIGNATURE_HEADER)) {
        (None, None) => return Ok(None),
        (Some(Ok(key)), Some(Ok(signed))) => (key, CallSignature::read(&signed)),
        (Some(_), Some(_)) => (String::new(), None),
        _ => {
            return Err(refused(format!(
                "a call names its key in {KEY_HEADER} and its signature in {SIGNATURE_HEADER}: both, or neither"
            )));
        }
    };
    let Some(signed) = signed.filter(|_| key.starts_with("ed25519:")) else {
        return Err(refused(format!(
            "{KEY_HEADER} is `ed25519:<hex>` and {SIGNATURE_HEADER} is `<milliseconds>.<base64url signature>`"
        )));
    };
    // The path and query as the agent sent them: the agent routes are merged into the API, never nested.
    let uri = request.uri();
    Ok(Some(Head {
        key,
        signed,
        method: request.method().as_str().to_owned(),
        path: uri.path_and_query().map_or("/", |path| path.as_str()).to_owned(),
        authorization: headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_owned(),
    }))
}

fn refused(said: String) -> Response {
    Failure::new(ErrorCode::Unauthorized, said).into_response()
}

#[cfg(test)]
#[path = "call_signature_tests.rs"]
pub(super) mod tests;
