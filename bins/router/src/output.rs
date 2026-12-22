//! A build that left `.vercel/output` (decision 0023): its `config.json` routes decide between a file under
//! `static/`, one of its functions (run by the host the agent writes beside them, reached through the app's
//! port), a redirect, or a status, or the page an `error` route names, after its middleware, if it has any, has had
//! its say (`middleware`). The routes' transforms of headers are applied on the way (`transforms`, decision 0149), and
//! their conditions read the request's host and headers (decision 0150).

use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_domain::{OutputOutcome, OutputResolution, OutputRoutes, OutputStep, Seen, Transform};

use crate::admitted::Admitted;
use crate::files;
use crate::images;
use crate::middleware::{self, Said};
use crate::proxy::plain as text;
use crate::serve::{Target, not_found, only_read, put_headers};
use crate::transforms;

/// The response, with the headers the routes add to it.
pub(crate) async fn answer(
    target: &Target<'_>,
    routes: &OutputRoutes,
    mut request: Admitted,
) -> (Response, Vec<(String, String)>) {
    let site = target.site;
    // Only GET and HEAD are answered from a file; anything else goes on to the functions.
    let readable = matches!(*request.method(), Method::GET | Method::HEAD);
    let exists = |path: &str| readable && site.is_some_and(|site| site.resolve(path).is_some());
    let method = request.method().as_str().to_owned();
    let asked =
        request.uri().path_and_query().map_or_else(|| request.uri().path().to_owned(), ToString::to_string);
    let seen = Seen { host: target.host.to_ascii_lowercase(), headers: request.readable() };
    let (mut step, mut added) = (routes.begin_seen(&method, &asked, seen, exists), Vec::new());
    let mut judged = false;
    let resolution = loop {
        let (function, mut walk) = match step {
            OutputStep::Done(resolution) => break resolution,
            OutputStep::Middleware { function, walk } => (function, walk),
        };
        if !target.app && target.reads_only {
            return (only_read(), Vec::new());
        }
        if !target.app {
            return (text(StatusCode::BAD_GATEWAY, "This build's functions are not running."), Vec::new());
        }
        request.changed(|headers| transforms::request(headers, &walk.take_request_transforms()));
        match middleware::call(target, &function, &mut request).await {
            Said::Answered(response) => return finished(response, added, &walk.response_transforms()),
            Said::GoOn { rewrite, headers } => {
                judged = true;
                added.extend(headers);
                walk.seen_again(request.readable());
                step = routes.resume(walk, &method, rewrite.as_deref(), exists);
            }
        }
    };
    // The path and query a function is given: the visitor's, or the one the middleware rewrote to, as the routes'
    // transforms left them, with what their destinations added under the query.
    let OutputResolution { outcome, mut headers, query, path, transforms } = resolution;
    let path = path.unwrap_or_else(|| request.uri().path().to_owned());
    added.append(&mut headers);
    request.changed(|headers| transforms::request(headers, &transforms));
    let mut response = match outcome {
        OutputOutcome::Elsewhere(url) => {
            crate::elsewhere::answer(target, &url, query.as_deref(), request).await
        }
        _ if target.reads_only => return (only_read(), Vec::new()),
        OutputOutcome::Redirect { location, status } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::PERMANENT_REDIRECT);
            (status, [(header::LOCATION, location)]).into_response()
        }
        OutputOutcome::Static(file) => file_at(target, routes, &file, request.headers()).await,
        OutputOutcome::Function(_) if images::only_files(&request) => not_found(None).await,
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
    if judged {
        response.extensions_mut().insert(Judged);
    }
    finished(response, added, &transforms)
}

/// On an answer the build's middleware let through: for this visitor, and perhaps not the next.
#[derive(Clone, Copy)]
pub(crate) struct Judged;

/// `response` with the routes' headers on it, then their transforms of it.
fn finished(
    mut response: Response,
    added: Vec<(String, String)>,
    transforms: &[Transform],
) -> (Response, Vec<(String, String)>) {
    put_headers(&mut response, added);
    transforms::response(response.headers_mut(), transforms);
    (response, Vec::new())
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
