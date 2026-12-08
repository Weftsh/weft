//! A build that left `.vercel/output` (decision 0023): its `config.json` routes decide between a file under
//! `static/`, one of its functions (run by the host the agent writes beside them, reached through the app's
//! port), a redirect, or a status, or the page an `error` route names, after its middleware, if it has any, has had
//! its say (`middleware`).

use axum::extract::Request;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_domain::{OutputOutcome, OutputResolution, OutputRoutes, OutputStep};

use crate::files;
use crate::middleware::{self, Said};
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
    let site = target.site;
    // Only GET and HEAD are answered from a file; anything else goes on to the functions.
    let readable = matches!(*request.method(), Method::GET | Method::HEAD);
    let exists = |path: &str| readable && site.is_some_and(|site| site.resolve(path).is_some());
    let method = request.method().as_str().to_owned();
    // The path and query a function is given: the visitor's, or the one the middleware rewrote to.
    let (mut path, mut query) = (request.uri().path().to_owned(), request.uri().query().map(str::to_owned));
    let (mut step, mut added) = (routes.begin(&method, &path, exists), Vec::new());
    let resolution = loop {
        let (function, walk) = match step {
            OutputStep::Done(resolution) => break resolution,
            OutputStep::Middleware { function, walk } => (function, walk),
        };
        if !target.app {
            return (text(StatusCode::BAD_GATEWAY, "This build's functions are not running."), Vec::new());
        }
        match middleware::call(target, &function, &mut request).await {
            Said::Answered(response) => return (response, added),
            Said::GoOn { rewrite, headers } => {
                added.extend(headers);
                if let Some(rewrite) = &rewrite {
                    let (to, asked) =
                        rewrite.split_once('?').map_or((rewrite.as_str(), None), |(p, q)| (p, Some(q)));
                    (path, query) = (to.to_owned(), asked.map(str::to_owned));
                }
                step = routes.resume(walk, &method, rewrite.as_deref(), exists);
            }
        }
    };
    let OutputResolution { outcome, mut headers, query: added_query } = resolution;
    added.append(&mut headers);
    // The query the routes' destinations added, under the visitor's own, as Vercel merges them.
    let query = weft_domain::merge_query(added_query.as_deref(), query.as_deref());
    let response = match outcome {
        OutputOutcome::Redirect { location, status } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::PERMANENT_REDIRECT);
            (status, [(header::LOCATION, location)]).into_response()
        }
        OutputOutcome::Static(file) => file_at(target, routes, &file, request.headers()).await,
        // A prerendered function's answers are kept (decision 0148).
        OutputOutcome::Function(name) => match routes.prerender(&name) {
            Some(prerender) => {
                let (named, asked) = ((name.as_str(), prerender), (path.as_str(), query.as_deref()));
                crate::prerender::answer(target, routes, named, asked, request).await
            }
            None => target.function(&name, &path, query.as_deref(), request).await,
        },
        OutputOutcome::ErrorPage { file, status } => {
            let mut response = file_at(target, routes, &file, request.headers()).await;
            if response.status() == StatusCode::OK {
                *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::NOT_FOUND);
            }
            response
        }
        OutputOutcome::Status(404) | OutputOutcome::NotFound => not_found(site).await,
        OutputOutcome::Status(status) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            text(status, status.canonical_reason().unwrap_or("This build answers with this status."))
        }
    };
    (response, added)
}

/// The file at `file` under `static/`, with the content type its override gives it, if any.
async fn file_at(target: &Target<'_>, routes: &OutputRoutes, file: &str, asked: &HeaderMap) -> Response {
    let Some((site, found)) = target.site.and_then(|site| Some((site, site.resolve(file)?))) else {
        return not_found(target.site).await;
    };
    let kind = routes.content_type(file).unwrap_or_else(|| files::content_type(&found));
    match target.state.gzipped.file(&site.root, &found, kind, asked).await {
        Some(sent) => sent,
        None => not_found(target.site).await,
    }
}
