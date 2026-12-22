//! A build output's prerendered functions (decision 0148): what they answer to `GET` and `HEAD` is kept by the router
//! (`page_cache`) and answered again until it expires, rendered again behind a stale answer, one render of a key at a
//! time (`specs/tla/PrerenderCache.tla`). The bypass token's cookie skips the cache; its header renders an answer
//! again now. Every answer says how it was found in `x-vercel-cache`, as Vercel's do.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use weft_adapter_crypto::RandomTokens;
use weft_contracts::Upstreams;
use weft_domain::{
    BYPASS_COOKIE, Freshness, OutputRoutes, Prerender, REVALIDATE_HEADER, kept_header, kept_status,
};
use weft_ports::Tokens;

use crate::firewall::Visitor;
use crate::page_body::{self, Read};
use crate::page_cache::{self, Answer, PageCache, Turn};
use crate::serve::Target;

/// Where a build output keeps its functions, and their fallbacks beside them, in the project's root directory.
const FUNCTIONS: &str = ".vercel/output/functions";

/// The header that says how an answer was found.
pub(crate) const CACHE_HEADER: &str = "x-vercel-cache";

/// Marks a render that runs behind a stale answer, which no visitor's browser waits on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Behind;

/// Why a render runs: the model's causes. A render that ran because its answer expired, or because the app asked,
/// marks the rest of its group stale; one a mark started marks nothing, so a group settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    Miss,
    Expired,
    Group,
    Revalidate,
}

/// A request for one prerendered function, and where its answer is kept. Not `Debug`: it holds the visitor's headers.
struct Page {
    name: String,
    prerender: Prerender,
    /// The query the answer is kept by.
    query_key: String,
    dir: PathBuf,
    file: PathBuf,
    /// The other functions of its group.
    group: Vec<String>,
    /// What of the visitor's request a render is given.
    path: String,
    query: Option<String>,
    headers: HeaderMap,
    visitor: Option<IpAddr>,
    /// Rendered behind a stale answer: no visitor waits on it.
    behind: bool,
}

impl Page {
    fn key(&self) -> String {
        format!("{}?{}", self.name, self.query_key)
    }

    /// The render's request: a `GET`, whatever the visitor asked with, so a `HEAD` keeps a whole answer.
    fn request(&self) -> Request {
        let mut request = Request::new(Body::empty());
        *request.method_mut() = Method::GET;
        request.headers_mut().clone_from(&self.headers);
        if let Some(visitor) = self.visitor {
            request.extensions_mut().insert(Visitor(visitor));
        }
        if self.behind {
            request.extensions_mut().insert(Behind);
        }
        request
    }
}

/// The answer for a request routed to the prerendered function `name`.
pub(crate) async fn answer(
    target: &Target<'_>,
    routes: &OutputRoutes,
    (name, prerender): (&str, &Prerender),
    (path, query): (&str, Option<&str>),
    request: Request,
) -> Response {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return target.function(name, path, query, request).await;
    }
    let token = |value: Option<&str>| value.is_some_and(|value| opens(prerender, value));
    if token(crate::cookies::cookie(request.headers(), BYPASS_COOKIE)) {
        return said(target.function(name, path, query, request).await, "BYPASS");
    }
    let revalidate = token(request.headers().get(REVALIDATE_HEADER).and_then(|value| value.to_str().ok()));
    let page = page(target, routes, (name, prerender), (path, query), &request);
    let cache = &target.state.pages;
    if revalidate {
        let turn = cache.wait_turn(&page.file).await;
        return said(render(target, &page, Cause::Revalidate, &turn).await, "REVALIDATED");
    }
    let (found, fresh) = match PageCache::read(&page.file, &page.key()).await {
        Some(kept) => (Some(kept), "HIT"),
        None => (fallback(target, &page).await, "PRERENDER"),
    };
    let Some(found) = found else { return wait(target, &page, Cause::Miss).await };
    let age = target.state.clock.now().as_millis().saturating_sub(found.rendered_ms) / 1000;
    match prerender.freshness(age, cache.marked(&page.file)) {
        Freshness::Fresh => served(found, age, fresh),
        Freshness::Stale => {
            let expired = prerender.expiration.is_some_and(|fresh| age >= fresh);
            behind(target, page, if expired { Cause::Expired } else { Cause::Group });
            served(found, age, "STALE")
        }
        Freshness::Gone => wait(target, &page, Cause::Expired).await,
    }
}

/// Whether `token` is the prerender's bypass token: digests compared in time that depends only on their length.
fn opens(prerender: &Prerender, token: &str) -> bool {
    let Some(kept) = &prerender.bypass_digest else { return false };
    let digest = RandomTokens.digest(token);
    let digest = digest.strip_prefix("sha256:").unwrap_or(&digest);
    crate::firewall::same(digest.as_bytes(), kept.as_bytes())
}

fn page(
    target: &Target<'_>,
    routes: &OutputRoutes,
    (name, prerender): (&str, &Prerender),
    (path, query): (&str, Option<&str>),
    request: &Request,
) -> Page {
    let route = target.route;
    let dir = target.state.data_dir().join("page-cache").join(&route.project).join(&route.revision);
    let query_key = prerender.query_key(query);
    let file = page_cache::file(&dir, &format!("{name}?{query_key}"));
    let group = prerender.group.map(|group| routes.grouped_with(name, group).map(str::to_owned).collect());
    let mut headers = HeaderMap::new();
    for (header, value) in request.headers() {
        // Only a revalidation that opens the cache is told it is one.
        if prerender.header_passed(header.as_str()) && header != REVALIDATE_HEADER {
            headers.append(header, value.clone());
        }
    }
    Page {
        name: name.to_owned(),
        prerender: prerender.clone(),
        query_key,
        dir,
        file,
        group: group.unwrap_or_default(),
        path: path.to_owned(),
        query: prerender.query_passed(query),
        headers,
        visitor: request.extensions().get::<Visitor>().map(|visitor| visitor.0),
        behind: false,
    }
}

/// The page's fallback as its first answer, as of when the build was kept on this server, read only from a file under
/// the build output's functions.
async fn fallback(target: &Target<'_>, page: &Page) -> Option<Answer> {
    let named = page.prerender.fallback.as_deref()?;
    // Asked for itself, never by way of what the build serves: one that is all functions has no `static` beside them.
    let compiled = target.state.compiled(target.route).ok()?;
    let functions = target.state.built(target.route, &compiled.spec, FUNCTIONS)?;
    let body = functions.read(&functions.path().join(named)).await?;
    let route = target.route;
    let deploy = target.state.data_dir().join("builds").join(&route.project);
    let kept = tokio::fs::metadata(deploy.join(format!("{}.deploy.json", route.revision))).await.ok()?;
    let kept = kept.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    let mut headers = page.prerender.initial_headers.clone();
    if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type")) {
        headers.push(("content-type".to_owned(), crate::files::content_type(Path::new(named)).to_owned()));
    }
    let status = page.prerender.initial_status.unwrap_or(200);
    let rendered_ms = u64::try_from(kept).unwrap_or(u64::MAX);
    Some(Answer { key: page.key(), status, headers, rendered_ms, body })
}

/// The answer once no other render of the page runs: rendered now, unless one that ended while it waited is fresh.
async fn wait(target: &Target<'_>, page: &Page, cause: Cause) -> Response {
    let cache = &target.state.pages;
    let turn = cache.wait_turn(&page.file).await;
    if let Some(kept) = PageCache::read(&page.file, &page.key()).await {
        let age = target.state.clock.now().as_millis().saturating_sub(kept.rendered_ms) / 1000;
        if page.prerender.freshness(age, cache.marked(&page.file)) == Freshness::Fresh {
            return served(kept, age, "HIT");
        }
    }
    said(render(target, page, cause, &turn).await, "MISS")
}

/// Renders the page again behind the stale answer a visitor was given, unless a render of it is on its way.
fn behind(target: &Target<'_>, mut page: Page, cause: Cause) {
    page.behind = true;
    let (state, route) = (Arc::clone(target.state), target.route.clone());
    let (host, secure, app) = (target.host.to_owned(), target.secure, target.app);
    tokio::spawn(async move {
        let Some(turn) = state.pages.try_turn(&page.file) else { return };
        let matched = state.load.matching(&Upstreams::key(&route.project, &route.revision));
        let target = Target::behind(&state, &route, &matched, (&host, secure), app);
        drop(render(&target, &page, cause, &turn).await);
    });
}

/// Renders the page, its turn held: keeps what the function answers when it is an answer to keep, and marks the
/// rest of its group stale when the cause says to.
async fn render(target: &Target<'_>, page: &Page, cause: Cause, turn: &Turn<'_>) -> Response {
    let started = target.state.clock.now().as_millis();
    let response = target.function(&page.name, &page.path, page.query.as_deref(), page.request()).await;
    let status = response.status().as_u16();
    if !kept_status(status) {
        return response;
    }
    let (parts, body) = response.into_parts();
    let body = match page_body::read(parts.headers.get(header::CONTENT_LENGTH), body).await {
        Read::Whole(body) => body,
        Read::Larger(body) => return Response::from_parts(parts, body),
        Read::CutOff => {
            return crate::proxy::plain(StatusCode::BAD_GATEWAY, "The function's answer was cut off.");
        }
    };
    let headers = parts.headers.iter().filter(|(name, _)| kept_header(name.as_str()));
    let headers =
        headers.filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())));
    let answer = Answer { key: page.key(), status, headers: headers.collect(), rendered_ms: started, body };
    let cache = &target.state.pages;
    if cache.keep(turn, &answer).await && matches!(cause, Cause::Expired | Cause::Revalidate) {
        for other in &page.group {
            cache.mark(&page_cache::file(&page.dir, &format!("{other}?{}", page.query_key))).await;
        }
    }
    served(answer, 0, "MISS")
}

/// A kept answer, `age` seconds old, saying how it was `found`.
fn served(answer: Answer, age: u64, found: &'static str) -> Response {
    let mut response = Response::new(Body::from(answer.body));
    *response.status_mut() = StatusCode::from_u16(answer.status).unwrap_or(StatusCode::OK);
    for (name, value) in answer.headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::try_from(value)) {
            response.headers_mut().append(name, value);
        }
    }
    response.headers_mut().insert(header::AGE, HeaderValue::from(age));
    said(response, found)
}

/// `response`, saying how it was found.
fn said(mut response: Response, found: &'static str) -> Response {
    response.headers_mut().insert(CACHE_HEADER, HeaderValue::from_static(found));
    response
}

#[cfg(test)]
#[path = "prerender_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "prerender_links_tests.rs"]
mod links_tests;
