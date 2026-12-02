//! A build that left `.vercel/output` (decision 0023): its `config.json` routes decide between a file under
//! `static/`, one of its functions (run by the host the agent writes beside them, reached through the app's
//! port), a redirect, or a status.

use axum::extract::Request;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_domain::{OutputOutcome, OutputRoutes};

use crate::files;
use crate::proxy::plain as text;
use crate::serve::{Target, not_found};

/// The header that names the function to the host. A visitor's own is always taken off first.
pub(crate) const FUNCTION_HEADER: &str = "x-weft-function";

/// The response, and the headers the routes add to it.
pub(crate) async fn answer(
    target: &Target<'_>,
    routes: &OutputRoutes,
    mut request: Request,
) -> (Response, Vec<(String, String)>) {
    request.headers_mut().remove(FUNCTION_HEADER);
    let uri = request.uri().clone();
    let site = target.site;
    // Only GET and HEAD are answered from a file; anything else goes on to the functions.
    let readable = matches!(*request.method(), Method::GET | Method::HEAD);
    let exists = |path: &str| readable && site.is_some_and(|site| site.resolve(path).is_some());
    let resolution = routes.resolve(request.method().as_str(), uri.path(), exists);
    let response = match resolution.outcome {
        OutputOutcome::Redirect { location, status } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::PERMANENT_REDIRECT);
            (status, [(header::LOCATION, location)]).into_response()
        }
        OutputOutcome::Static(file) => file_at(target, routes, &file).await,
        OutputOutcome::Function(_) if !target.app => {
            text(StatusCode::BAD_GATEWAY, "This build's functions are not running.")
        }
        OutputOutcome::Function(name) => match HeaderValue::try_from(name) {
            Ok(name) => {
                request.headers_mut().insert(FUNCTION_HEADER, name);
                target.to_app(uri.path(), uri.query(), request).await
            }
            Err(_) => text(StatusCode::BAD_GATEWAY, "This build names a function the router cannot call."),
        },
        OutputOutcome::Status(404) | OutputOutcome::NotFound => not_found(site).await,
        OutputOutcome::Status(status) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            text(status, status.canonical_reason().unwrap_or("This build answers with this status."))
        }
    };
    (response, resolution.headers)
}

/// The file at `file` under `static/`, with the content type its override gives it, if any.
async fn file_at(target: &Target<'_>, routes: &OutputRoutes, file: &str) -> Response {
    let found = target.site.and_then(|site| site.resolve(file));
    let Some(bytes) = found.as_ref().and_then(|found| std::fs::read(found).ok()) else {
        return not_found(target.site).await;
    };
    let kind = match (routes.content_type(file), &found) {
        (Some(kind), _) => kind.to_owned(),
        (None, Some(found)) => files::content_type(found).to_owned(),
        (None, None) => "application/octet-stream".to_owned(),
    };
    ([(header::CONTENT_TYPE, kind)], bytes).into_response()
}
