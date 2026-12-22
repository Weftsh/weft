//! A build's answer. By its build output's own routes where it left one (`output`); else by its `vercel.json` (or
//! `platform.json`): its redirects, then its files, then its rewrites, and its functions in `api/` where it has any
//! (decision 0135), in the order Vercel tries them (`RouteTable`).

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_domain::{RouteOutcome, RouteRequest, merge_query};

use crate::admitted::Admitted;
use crate::output;
use crate::proxy::plain as text;
use crate::serve::{Target, only_read};
use crate::state::Compiled;

/// The response, and the headers the build's rules add to it: the one way a request reaches a build's files and app.
pub(crate) async fn answer(
    target: &Target<'_>,
    compiled: &Compiled,
    request: Admitted,
) -> (Response, Vec<(String, String)>) {
    if let Some(routes) = &compiled.output {
        return output::answer(target, routes, request).await;
    }
    let uri = request.uri().clone();
    let (request_headers, cookies) = (request.readable(), crate::cookies::readable(request.headers()));
    let query = parse_query(uri.query().unwrap_or(""));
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
        // A URL the deploy itself names: a path is from the root (`RouteOutcome::Rewrite`).
        RouteOutcome::Rewrite { destination } if !destination.starts_with('/') => {
            let asked = destination.split('#').next().unwrap_or_default();
            let query = merge_query(asked.split_once('?').map(|(_, query)| query), uri.query());
            crate::elsewhere::answer(target, &destination, query.as_deref(), request).await
        }
        _ if target.reads_only => return (only_read(), Vec::new()),
        RouteOutcome::Redirect { location, status } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::PERMANENT_REDIRECT);
            (status, [(header::LOCATION, location)]).into_response()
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

fn parse_query(text: &str) -> Vec<(String, String)> {
    text.split('&')
        .filter_map(|pair| {
            let pair = pair.trim();
            (!pair.is_empty()).then(|| match pair.split_once('=') {
                Some((k, v)) => (k.to_owned(), v.to_owned()),
                None => (pair.to_owned(), String::new()),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "routed_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "routed_spelling_tests.rs"]
mod spelling_tests;
