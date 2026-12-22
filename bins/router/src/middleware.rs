//! A build's middleware (`middlewarePath` on a Build Output API route, as Next.js writes it): a function the
//! router calls with the request before going on through the routes. Its answer says what happens next, in
//! the headers Vercel's own router reads:
//!
//! - `x-middleware-next: 1`: go on as the request was.
//! - `x-middleware-rewrite: <url>`: go on at that path and query, on this site.
//! - `x-middleware-override-headers: a,b` with `x-middleware-request-a: ...`: the request goes on with just
//!   those headers (the host is kept, and what the router says itself is said whatever they hold: `admitted`).
//! - anything else: its answer is the visitor's (a redirect, a refusal, a page).
//!
//! Its other headers (`set-cookie`, its own) go on the final answer when it says to go on.

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::Response;
use weft_domain::CanonicalPath;

use crate::admitted::Admitted;
use crate::names::{
    self, MIDDLEWARE, MIDDLEWARE_NEXT, MIDDLEWARE_OVERRIDE, MIDDLEWARE_REQUEST, MIDDLEWARE_REWRITE, Whose,
};
use crate::proxy::plain as text;
use crate::serve::Target;

/// Headers of the middleware's answer that describe that answer alone, never the final one.
const ITS_OWN: [&str; 8] = [
    "content-length",
    "content-type",
    "content-encoding",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "date",
    "server",
];

/// What the middleware said.
pub(crate) enum Said {
    /// Go on, at `rewrite` (a path and query) if it rewrote, with `headers` added to the final answer.
    GoOn { rewrite: Option<String>, headers: Vec<(String, String)> },
    /// Its answer is the visitor's.
    Answered(Response),
}

/// Calls `function` with `request` as the visitor sent it, but with no body, which stays for where the request
/// goes next, and with its path in the one spelling the build's routes and files are read by (`CanonicalPath`): what
/// it guards is what the router then serves. The request's headers are changed as the middleware asks.
pub(crate) async fn call(target: &Target<'_>, function: &str, request: &mut Admitted) -> Said {
    let Ok(name) = HeaderValue::try_from(function) else {
        return Said::Answered(text(
            StatusCode::BAD_GATEWAY,
            "This build names middleware the router cannot call.",
        ));
    };
    let uri = request.uri().clone();
    let asked = request.head().request(request.method().clone(), uri.clone()).calling(name);
    let answer = target.to_app(CanonicalPath::of(uri.path()).as_str(), uri.query(), asked).await;
    let headers = answer.headers();
    let rewrite = headers.get(MIDDLEWARE_REWRITE).and_then(|v| v.to_str().ok()).map(str::to_owned);
    if rewrite.is_none() && headers.get(MIDDLEWARE_NEXT).is_none() {
        return Said::Answered(without_its_own(answer));
    }
    let rewrite = match rewrite.map(|to| on_this_site(&to, target.host)) {
        None => None,
        Some(Some(path)) => Some(path),
        Some(None) => {
            let refused =
                "This build's middleware rewrites to another site, which the router does not follow yet.";
            return Said::Answered(text(StatusCode::BAD_GATEWAY, refused));
        }
    };
    request.changed(|asked| override_headers(headers, asked));
    let kept = headers
        .iter()
        .filter(|(name, _)| !name.as_str().starts_with(MIDDLEWARE) && !ITS_OWN.contains(&name.as_str()))
        .filter_map(|(name, value)| Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned())))
        .collect();
    Said::GoOn { rewrite, headers: kept }
}

/// The middleware's own answer, without the headers that steer the router.
fn without_its_own(mut answer: Response) -> Response {
    let steering: Vec<HeaderName> =
        answer.headers().keys().filter(|name| name.as_str().starts_with(MIDDLEWARE)).cloned().collect();
    for name in steering {
        answer.headers_mut().remove(name);
    }
    answer
}

/// The path and query `to` names, when it is a path or a URL on `host`.
fn on_this_site(to: &str, host: &str) -> Option<String> {
    // nosemgrep: path-checked-by-hand -- the app's own word for one of its paths, never a browser's `Location`.
    if to.starts_with('/') && !to.starts_with("//") {
        return Some(to.to_owned());
    }
    let rest = to.strip_prefix("https://").or_else(|| to.strip_prefix("http://"))?;
    let (authority, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
    let named = authority.rsplit_once(':').map_or(authority, |(name, _)| name);
    let ours = host.rsplit_once(':').map_or(host, |(name, _)| name);
    named.eq_ignore_ascii_case(ours).then(|| path.to_owned())
}

/// The request headers the middleware set, and the names of those it changed: with `x-middleware-override-headers`, the
/// request keeps only those it lists (and its host and forwarding headers), each with the value it gave.
fn override_headers(said: &HeaderMap, request: &mut HeaderMap) -> Vec<HeaderName> {
    let listed: Option<Vec<String>> =
        said.get(MIDDLEWARE_OVERRIDE).and_then(|v| v.to_str().ok()).map(|list| {
            list.split(',').map(|name| name.trim().to_ascii_lowercase()).filter(|n| !n.is_empty()).collect()
        });
    if let Some(listed) = &listed {
        let kept = |name: &str| {
            let said = matches!(names::whose(name), Some(Whose::Router | Whose::Proxy));
            listed.iter().any(|l| l == name) || name == "host" || said
        };
        let gone: Vec<HeaderName> = request.keys().filter(|name| !kept(name.as_str())).cloned().collect();
        for name in gone {
            request.remove(name);
        }
    }
    let mut changed = Vec::new();
    for (name, value) in said {
        let Some(set) = name.as_str().strip_prefix(MIDDLEWARE_REQUEST) else { continue };
        let allowed = listed.as_ref().is_none_or(|listed| listed.iter().any(|l| l == set));
        if let (true, Ok(set)) = (allowed, HeaderName::try_from(set)) {
            // It says again each header it leaves as it came, too.
            if !request.get_all(&set).iter().eq([value]) {
                changed.push(set.clone());
            }
            request.insert(set, value.clone());
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_rewrite_only_on_this_site() {
        assert_eq!(on_this_site("/about?x=1", "shop.weft.test"), Some("/about?x=1".to_owned()));
        assert_eq!(
            on_this_site("https://shop.weft.test/about", "shop.weft.test:8080"),
            Some("/about".to_owned())
        );
        assert_eq!(on_this_site("http://SHOP.weft.test:3000", "shop.weft.test"), Some("/".to_owned()));
        assert_eq!(on_this_site("https://evil.example/about", "shop.weft.test"), None);
        assert_eq!(on_this_site("//evil.example/about", "shop.weft.test"), None);
    }

    #[test]
    fn keeps_only_the_request_headers_the_middleware_lists() {
        let mut said = HeaderMap::new();
        said.insert(MIDDLEWARE_OVERRIDE, HeaderValue::from_static("x-greeting, accept"));
        said.insert("x-middleware-request-x-greeting", HeaderValue::from_static("hello"));
        said.insert("x-middleware-request-cookie", HeaderValue::from_static("smuggled=1"));
        let mut request = HeaderMap::new();
        for (name, value) in
            [("host", "shop"), ("accept", "*/*"), ("cookie", "a=1"), ("x-forwarded-for", "1.2.3.4")]
        {
            request.insert(name, HeaderValue::from_static(value));
        }
        override_headers(&said, &mut request);
        let mut names: Vec<&str> = request.keys().map(HeaderName::as_str).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["accept", "host", "x-forwarded-for", "x-greeting"],
            "a header it does not list goes"
        );
        assert_eq!(request["x-greeting"], "hello");
    }
}
