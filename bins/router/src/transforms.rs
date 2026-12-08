//! A build output route's transforms of headers (decision 0149): the request's, applied before the middleware or the
//! function sees it, and the response's, applied to whatever answered after the routes' own headers. A header the
//! router itself puts on a request (who signed in, the function to call) and those that frame a message on the
//! connection are never reached: a transform cannot forge the one or split the other.

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use weft_contracts::IDENTITY_HEADER;
use weft_domain::{Transform, TransformOp, TransformScope};

use crate::output::FUNCTION_HEADER;

/// Headers that say where one message ends and the next begins, or how the connection is used.
const FRAMING: [&str; 8] = [
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "te",
    "trailer",
    "upgrade",
    "proxy-connection",
];

/// Whether the router itself puts header `name` on a request.
pub(crate) fn owned(name: &str) -> bool {
    [IDENTITY_HEADER, FUNCTION_HEADER].iter().any(|own| own.eq_ignore_ascii_case(name))
}

/// Applies the request's transforms among `transforms`, in order.
pub(crate) fn request(headers: &mut HeaderMap, transforms: &[Transform]) {
    apply(headers, transforms, TransformScope::RequestHeaders, owned);
}

/// Applies the response's transforms among `transforms`, in order.
pub(crate) fn response(headers: &mut HeaderMap, transforms: &[Transform]) {
    apply(headers, transforms, TransformScope::ResponseHeaders, |_| false);
}

fn apply(
    headers: &mut HeaderMap,
    transforms: &[Transform],
    scope: TransformScope,
    owned: impl Fn(&str) -> bool,
) {
    for transform in transforms.iter().filter(|t| t.scope == scope) {
        let Some(key) = &transform.key else { continue };
        let present: Vec<String> = headers.keys().map(|name| name.as_str().to_owned()).collect();
        for name in key.keys(present.iter().map(String::as_str), true) {
            let framing = FRAMING.iter().any(|f| f.eq_ignore_ascii_case(&name));
            let Ok(name) = HeaderName::try_from(name.as_str()) else { continue };
            if framing || owned(name.as_str()) {
                continue;
            }
            if transform.op != TransformOp::Append {
                headers.remove(&name);
            }
            if transform.op != TransformOp::Delete {
                for value in transform.args.iter().filter_map(|arg| HeaderValue::try_from(arg.as_str()).ok())
                {
                    headers.append(name.clone(), value);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "transforms_tests.rs"]
mod tests;
