//! A build output's prerendered functions (decision 0148): what they answer to `GET` and `HEAD` is kept by the router
//! (`page_cache`) and answered again until it expires, rendered again behind a stale answer, one render of a key at a
//! time (`specs/tla/PrerenderCache.tla`). The bypass token's cookie skips the cache; its header renders an answer
//! again now. Every answer says how it was found in `x-vercel-cache`, as Vercel's do.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::Response;
use weft_adapter_crypto::RandomTokens;
use weft_contracts::Upstreams;
use weft_domain::{
    BYPASS_COOKIE, CanonicalPath, Freshness, OutputRoutes, Prerender, REVALIDATE_HEADER, kept_header,
    kept_status,
};
use weft_ports::Tokens;

use crate::admitted::{Admitted, Head, KeptHead};
use crate::names::CACHE_HEADER;
use crate::page_body::{self, Read};
use crate::page_cache::{Answer, Key, LARGEST, PageCache, Turn};
use crate::serve::{Target, is_uptime_check, wants_a_page};

/// Marks a render that is kept, whose own headers say nothing of who waits on it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Render {
    /// Whether a browser waits, which can be shown a page meanwhile: not behind a stale answer, where nobody does.
    pub(crate) for_a_browser: bool,
}

/// Why a render runs: the model's causes. A render that ran because its answer expired, or because the app asked,
/// marks the rest of its group stale; one a mark started marks nothing, so a group settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    Miss,
    Expired,
    Group,
    Revalidate,
}

/// A request for one prerendered function, and where its answer is kept.
struct Page {
    /// What the answer is kept by, which is what of the visitor's request its render is given.
    key: Key,
    prerender: Prerender,
    dir: PathBuf,
    file: PathBuf,
    /// The other functions of its group.
    group: Vec<String>,
    /// The headers its render is given.
    head: Head,
    render: Render,
}

impl Page {
    /// The render's request: a `GET`, whatever the visitor asked with, so a `HEAD` keeps a whole answer.
    fn request(&self) -> Admitted {
        self.head.request(Method::GET, Uri::default()).marked(self.render)
    }
}

/// The answer for a request routed to the prerendered function `name`.
pub(crate) async fn answer(
    target: &Target<'_>,
    routes: &OutputRoutes,
    (name, prerender): (&str, &Prerender),
    (path, query): (&str, Option<&str>),
    request: Admitted,
) -> Response {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return target.function(name, path, query, request).await;
    }
    let token = |value: Option<&str>| value.is_some_and(|value| opens(prerender, value));
    if token(crate::cookies::cookie(request.headers(), BYPASS_COOKIE)) {
        return said(target.function(name, path, query, request).await, "BYPASS");
    }
    let revalidate = token(request.headers().get(REVALIDATE_HEADER).and_then(|value| value.to_str().ok()));
    let Some(page) = page(target, routes, (name, prerender), (path, query), &request) else {
        return said(target.function(name, path, query, request).await, "BYPASS");
    };
    let cache = &target.state.pages;
    if revalidate {
        let turn = cache.wait_turn(&page.file).await;
        return said(render(target, &page, Cause::Revalidate, &turn).await, "REVALIDATED");
    }
    let (found, fresh) = match PageCache::read(&page.file, &page.key).await {
        Some(kept) => (Some(kept), "HIT"),
        None => (fallback(target, &page).await, "PRERENDER"),
    };
    // An uptime check has no page rendered: it wakes no app, and what is said for one asleep is no page of the app's
    // (decision 0055). It is told how the app stands, or sent what is kept.
    let check = is_uptime_check(&request);
    let aged = found.map(|found| {
        let age = target.state.clock.now().as_millis().saturating_sub(found.rendered_ms) / 1000;
        (found, age, prerender.freshness(age, cache.marked(&page.file)))
    });
    match aged {
        Some((found, age, Freshness::Fresh)) => served(found, age, fresh),
        Some((found, age, Freshness::Stale)) => {
            let expired = prerender.expiration.is_some_and(|fresh| age >= fresh);
            if !check {
                behind(target, page, if expired { Cause::Expired } else { Cause::Group });
            }
            served(found, age, "STALE")
        }
        None | Some((.., Freshness::Gone)) if check => {
            said(target.function(name, path, query, request).await, "BYPASS")
        }
        None => wait(target, &page, Cause::Miss).await,
        Some((.., Freshness::Gone)) => wait(target, &page, Cause::Expired).await,
    }
}

/// Whether `token` is the prerender's bypass token: digests compared in time that depends only on their length.
fn opens(prerender: &Prerender, token: &str) -> bool {
    let Some(kept) = &prerender.bypass_digest else { return false };
    let digest = RandomTokens.digest(token);
    let digest = digest.strip_prefix("sha256:").unwrap_or(&digest);
    crate::firewall::same(digest.as_bytes(), kept.as_bytes())
}

/// The page a request asks for, or none where its answer would be one visitor's alone.
fn page(
    target: &Target<'_>,
    routes: &OutputRoutes,
    (name, prerender): (&str, &Prerender),
    (path, query): (&str, Option<&str>),
    request: &Admitted,
) -> Option<Page> {
    let route = target.route;
    let dir = target.state.data_dir().join("page-cache").join(&route.project).join(&route.revision);
    let KeptHead { head, host, given } = request.kept_head(target.state, prerender)?;
    let query = prerender.query_key(query);
    let key = Key { name: name.to_owned(), query, path: CanonicalPath::of(path), host, given };
    let file = key.file(&dir);
    let group = prerender.group.map(|group| routes.grouped_with(name, group).map(str::to_owned).collect());
    Some(Page {
        key,
        prerender: prerender.clone(),
        dir,
        file,
        group: group.unwrap_or_default(),
        head,
        render: Render { for_a_browser: wants_a_page(request) },
    })
}

/// The page's fallback as its first answer, as of when the build was kept on this server, read only from a file under
/// the build output's functions, and no larger than an answer that is kept. Those are opened from the checkout, not
/// through `static/`, which a build may omit. It stands for every host until the page is rendered at one: from then on
/// it is the older of the two.
async fn fallback(target: &Target<'_>, page: &Page) -> Option<Answer> {
    let named = page.prerender.fallback.as_deref()?;
    if target.state.pages.kept_elsewhere(&page.file).await {
        return None;
    }
    let compiled = target.state.compiled(target.route).ok()?;
    let functions = target.state.functions(target.route, &compiled.spec)?;
    let body = functions.read(&functions.path().join(named), LARGEST).await?;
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
    Some(Answer { key: page.key.to_string(), status, headers, rendered_ms, body })
}

/// The answer once no other render of the page runs: rendered now, unless one that ended while it waited is fresh.
async fn wait(target: &Target<'_>, page: &Page, cause: Cause) -> Response {
    let cache = &target.state.pages;
    let turn = cache.wait_turn(&page.file).await;
    if let Some(kept) = PageCache::read(&page.file, &page.key).await {
        let age = target.state.clock.now().as_millis().saturating_sub(kept.rendered_ms) / 1000;
        if page.prerender.freshness(age, cache.marked(&page.file)) == Freshness::Fresh {
            return served(kept, age, "HIT");
        }
    }
    said(render(target, page, cause, &turn).await, "MISS")
}

/// Renders the page again behind the stale answer a visitor was given, unless a render of it is on its way.
fn behind(target: &Target<'_>, mut page: Page, cause: Cause) {
    page.render = Render { for_a_browser: false };
    let (state, route) = (Arc::clone(target.state), target.route.clone());
    let (host, app) = (target.host.to_owned(), target.app);
    tokio::spawn(async move {
        let Some(turn) = state.pages.try_turn(&page.file) else { return };
        let matched = state.load.matching(&Upstreams::key(&route.project, &route.revision));
        let target = Target::behind(&state, &route, &matched, &host, app);
        drop(render(&target, &page, cause, &turn).await);
    });
}

/// Renders the page, its turn held: keeps what the function answers when it is an answer to keep, and marks the
/// rest of its group stale when the cause says to, the same page at its other paths with it. At the app's other hosts
/// only where the app asked, whose word is for them all.
async fn render(target: &Target<'_>, page: &Page, cause: Cause, turn: &Turn) -> Response {
    let started = target.state.clock.now().as_millis();
    let (key, query) = (&page.key, page.prerender.query_passed(&page.key.query));
    let response = target.function(&key.name, key.path.as_str(), query, page.request()).await;
    let status = response.status().as_u16();
    if !kept_status(status) {
        return response;
    }
    let (parts, body) = response.into_parts();
    let body = match page_body::read(parts.headers.get(header::CONTENT_LENGTH), body, LARGEST).await {
        Read::Whole(body) => body,
        Read::Larger(body) => return Response::from_parts(parts, body),
        Read::CutOff => {
            return crate::proxy::plain(StatusCode::BAD_GATEWAY, "The function's answer was cut off.");
        }
    };
    let headers = parts.headers.iter().filter(|(name, _)| kept_header(name.as_str()));
    let headers =
        headers.filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())));
    let answer =
        Answer { key: key.to_string(), status, headers: headers.collect(), rendered_ms: started, body };
    let cache = &target.state.pages;
    // The app's word is for every host, whether or not there was room to keep the page here.
    let asked = cause == Cause::Revalidate;
    let kept = cache.keep(turn, &answer).await;
    if asked || (kept && cause == Cause::Expired) {
        for name in std::iter::once(&key.name).chain(&page.group) {
            if asked {
                cache.mark(&page.dir, (name, &key.query), &page.file).await;
            } else {
                cache.mark_at_its_host(&page.dir, (name, &key.query), &page.file).await;
            }
        }
    }
    if asked {
        cache.renewed_everywhere(&page.file).await;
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

#[cfg(test)]
#[path = "prerender_spelling_tests.rs"]
mod spelling_tests;

#[cfg(test)]
#[path = "prerender_host_tests.rs"]
mod host_tests;
