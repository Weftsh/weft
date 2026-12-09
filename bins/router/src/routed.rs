//! A build routed by its `vercel.json` (or `platform.json`): its redirects, then its files, then its rewrites, and
//! its functions in `api/` where it has any (decision 0135), in the order Vercel tries them (`RouteTable`).

use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_domain::{RouteOutcome, RouteRequest, merge_query};

use crate::output::FUNCTION_HEADER;
use crate::proxy::plain as text;
use crate::serve::Target;
use crate::state::Compiled;

/// The response, and the headers the build's rules add to it.
pub(crate) async fn answer(
    target: &Target<'_>,
    compiled: &Compiled,
    mut request: Request,
) -> (Response, Vec<(String, String)>) {
    // Only the router names a function to the host: a visitor's own is always taken off first.
    request.headers_mut().remove(FUNCTION_HEADER);
    let (uri, headers) = (request.uri().clone(), request.headers().clone());
    let request_headers: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_owned(), v.to_owned())))
        .collect();
    let cookies = parse_pairs(headers.get(header::COOKIE).and_then(|c| c.to_str().ok()).unwrap_or(""), ';');
    let query = parse_pairs(uri.query().unwrap_or(""), '&');
    let route_request = RouteRequest {
        path: uri.path(),
        host: target.host,
        headers: &request_headers,
        cookies: &cookies,
        query: &query,
    };
    let site = target.site;
    let resolution =
        compiled.table.resolve(&route_request, |path| site.is_some_and(|site| site.resolve(path).is_some()));
    let response = match resolution.outcome {
        RouteOutcome::Redirect { location, status } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::PERMANENT_REDIRECT);
            (status, [(header::LOCATION, location)]).into_response()
        }
        RouteOutcome::Rewrite { destination }
            if destination.starts_with("http://") || destination.starts_with("https://") =>
        {
            text(StatusCode::BAD_GATEWAY, "Rewrites to other hosts are not supported on Weft yet.")
        }
        RouteOutcome::Rewrite { destination } => {
            let (path, rewritten_query) = match destination.split_once('?') {
                Some((path, query)) => (path, Some(query)),
                None => (destination.as_str(), None),
            };
            // The visitor's query over the destination's: a parameter both name keeps the visitor's value.
            let query = merge_query(rewritten_query, uri.query());
            target.respond(path, query.as_deref(), request).await
        }
        // The visitor's path, with the values its route gives (a dynamic segment's, a rewrite's) added to its query.
        RouteOutcome::Function { name, query } => {
            let query = merge_query(uri.query(), query.as_deref());
            target.function(&name, uri.path(), query.as_deref(), request).await
        }
        // Under `/api` with no function to answer: Vercel's own 404, not the build's page.
        RouteOutcome::NotFound => text(StatusCode::NOT_FOUND, "Not found."),
        RouteOutcome::Serve => target.respond(uri.path(), uri.query(), request).await,
    };
    (response, resolution.headers)
}

fn parse_pairs(text: &str, separator: char) -> Vec<(String, String)> {
    text.split(separator)
        .filter_map(|pair| {
            let pair = pair.trim();
            (!pair.is_empty()).then(|| match pair.split_once('=') {
                Some((k, v)) => (k.to_owned(), v.to_owned()),
                None => (pair.to_owned(), String::new()),
            })
        })
        .collect()
}
