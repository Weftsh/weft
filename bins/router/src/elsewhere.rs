//! Another site a build's routes send a visitor's request on to: a `vercel.json` rewrite, or a build output route,
//! whose destination is a whole `http` or `https` address (decision 0154). The site is asked in the visitor's name, as
//! on Vercel: with their method, body, headers and cookies, under its own `Host`, and with what was asked here in the
//! `X-Forwarded-*` headers. Its answer is the visitor's, streamed as it comes, a redirect of its included. It is told
//! nothing Weft says to an app alone (who signed in, which app called, which job this is), and nothing of it is kept.
//!
//! Which addresses a site may stand at is `weft_adapter_fetch::Origins`'s to say: a deploy, or one of its variables,
//! names the site, and the router stands in the server's own network. The app is not woken, nor counted as busy: it
//! has no part in the answer. A site that leads back here is asked a few times at most, each router on the way adding
//! itself to `CDN-Loop` (RFC 8586).

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::Response;
use hyper::body::Incoming;
use weft_adapter_fetch::{OriginError, Origins};
use weft_domain::RemoteUrl;

use crate::admitted::Admitted;
use crate::images;
use crate::proxy::{self, plain as text};
use crate::serve::{Target, not_found};

/// Where each router a request passes on its way to another site names itself.
const PASSED: HeaderName = HeaderName::from_static("cdn-loop");
/// What a router of Weft's says there.
const HERE: &str = "weft";
/// How many of Weft's routers send one request on: an app before another before a third is no loop.
const MOST: usize = 5;

/// What the site at `to`, a URL the deploy names, answers `request` for the path in that URL with `query`.
pub(crate) async fn answer(
    target: &Target<'_>,
    to: &str,
    query: Option<&str>,
    mut request: Admitted,
) -> Response {
    if images::only_files(&request) {
        return not_found(None).await;
    }
    target.matched.not_the_apps();
    let path = request.uri().path().to_owned();
    let (Some(origins), Some(url)) = (&target.state.origins, RemoteUrl::parse(to)) else {
        return refused(target.host, &path, OriginError::Unreachable("its address cannot be read"));
    };
    if passed(request.headers()) >= MOST {
        eprintln!("{}: {path} leads to another site and back here, over and over", target.host);
        let said = "This page leads to another site that leads back here, over and over.";
        return text(StatusCode::LOOP_DETECTED, said);
    }
    request.changed(|headers| {
        headers.append(PASSED, HeaderValue::from_static(HERE));
        vec![PASSED]
    });
    let asked = query.map_or_else(|| url.path.clone(), |query| format!("{}?{query}", url.path));
    let site = Origin { origins, url: &url, asked: &path };
    proxy::to_site(site, &asked, target.host, request).await
}

/// A site, and the path a visitor asked here for that leads to it.
pub(crate) struct Origin<'a> {
    origins: &'a Origins<Body>,
    url: &'a RemoteUrl,
    asked: &'a str,
}

impl Origin<'_> {
    /// What the site answers `request`, or what the visitor of `host` is told where it answers nothing.
    pub(crate) async fn ask(
        &self,
        host: &str,
        request: Request,
    ) -> Result<axum::http::Response<Incoming>, Response> {
        self.origins.ask(self.url, request).await.map_err(|error| refused(host, self.asked, error))
    }
}

/// How often a router of Weft's has sent a request with `headers` on to another site already.
fn passed(headers: &HeaderMap) -> usize {
    let named = headers.get_all(PASSED).iter().filter_map(|value| value.to_str().ok());
    // Each names itself, and may say more of itself after a `;`.
    let names = named.flat_map(|value| value.split(',')).filter_map(|entry| entry.split(';').next());
    names.filter(|name| name.trim().eq_ignore_ascii_case(HERE)).count()
}

/// The answer where the site was not asked, or did not answer: why, to the visitor and in the router's log, without
/// its address, as a variable of the project's may have filled it.
fn refused(host: &str, path: &str, error: OriginError) -> Response {
    let (status, said) = match error {
        OriginError::NotPublic => (
            StatusCode::BAD_GATEWAY,
            "This page comes from another site, whose address is private or this server's own: only a site at a public \
             address is asked."
                .to_owned(),
        ),
        OriginError::Unreachable(why) => (
            StatusCode::BAD_GATEWAY,
            format!("This page comes from another site, which did not answer: {why}."),
        ),
        OriginError::TooLate => (
            StatusCode::GATEWAY_TIMEOUT,
            "This page comes from another site, which took too long to answer.".to_owned(),
        ),
    };
    eprintln!("{host}: {path} is another site's to answer: {error}");
    text(status, &said)
}

#[cfg(test)]
#[path = "elsewhere_tests.rs"]
mod tests;
