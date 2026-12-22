//! What a render that is kept for every visitor is told of the one who had it made (decision 0148). Nothing about them:
//! not their cookies, their address, their language or their browser, for whoever asks next is sent the same page. It is
//! told where the page is asked for (the host, the scheme and the port, as an app writes them in its links), what the
//! build itself says on the request (its routes' transforms and its middleware), and each header its `allowHeader`
//! names. All of it is what the page is kept by, with its path and query, so two requests that would be answered
//! otherwise never share an answer: two hosts of an app that serves a page for each, or two languages of one that asks
//! for `Accept-Language`.

use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use weft_domain::{Prerender, REVALIDATE_HEADER};

use super::{Admitted, Head, Told};
use crate::names::{self, Whose};
use crate::state::RouterState;

/// What a render says it takes: a page, as a browser does. A function may answer a program another way.
const A_PAGE: HeaderValue = HeaderValue::from_static("text/html,*/*;q=0.8");
/// Whose browser it says it is: nobody's.
const NOBODYS: HeaderValue = HeaderValue::from_static("Mozilla/5.0 (compatible; weft-prerender)");

/// The visitor's address, by each name the router says it.
const ADDRESS: [&str; 3] = [names::FORWARDED_FOR, names::VERCEL_FORWARDED_FOR, names::REAL_IP];

/// The head of a render that is kept, and what of it the page is kept by.
pub(crate) struct KeptHead {
    pub(crate) head: Head,
    /// The host it is asked for, with a port that is not the scheme's own.
    pub(crate) host: String,
    /// Every header it carries, written out.
    pub(crate) given: String,
}

impl Admitted {
    /// The head of the render that answers this request for `prerender`'s page and is kept. None where the answer is
    /// this visitor's alone: the build asks who they are and they are someone, or they name a port no visitor of this
    /// router comes by, which anyone could make up by the thousand.
    pub(crate) fn kept_head(&self, state: &RouterState, prerender: &Prerender) -> Option<KeptHead> {
        let named = |name: &str| prerender.allow_header.is_some() && prerender.header_passed(name);
        if self.told.who.keys().any(|name| named(name.as_str())) {
            return None;
        }
        let asked = crate::entry::asked_host(self.headers())?;
        let secure = self.told.asked.get(names::FORWARDED_PROTO).is_some_and(|proto| proto == "https");
        let port = asked.port().filter(|port| *port != if secure { 443 } else { 80 });
        if port.is_some_and(|port| !state.forwarder.takes(port)) {
            return None;
        }
        let host = port.map_or_else(|| asked.name().to_owned(), |port| format!("{}:{port}", asked.name()));
        let mut headers = HeaderMap::new();
        if prerender.allow_header.is_none() {
            headers.insert(header::ACCEPT, A_PAGE);
            headers.insert(header::USER_AGENT, NOBODYS);
        }
        let given = |name: &&HeaderName| {
            // What the router says itself is put on as the render leaves, and only a revalidation that opens the cache
            // is told it is one.
            let the_routers = matches!(names::whose(name.as_str()), Some(Whose::Weft | Whose::Router));
            let passed = prerender.header_passed(name.as_str()) && **name != REVALIDATE_HEADER;
            passed && !the_routers && (named(name.as_str()) || self.the_builds(name))
        };
        for name in self.headers().keys().filter(given) {
            headers.remove(name);
            for value in self.headers().get_all(name) {
                headers.append(name.clone(), value.clone());
            }
        }
        headers.insert(header::HOST, HeaderValue::try_from(&host).ok()?);
        let mut asked = self.told.asked.clone();
        for name in ADDRESS.into_iter().filter(|name| !named(name)) {
            asked.remove(name);
        }
        let given = written_out(headers.iter().chain(&asked));
        let told = Told { asked, who: HeaderMap::new() };
        Some(KeptHead { head: Head { headers, told, visitor: None }, host, given })
    }

    /// Whether the build itself says the header `name` of this request, other than one that opens the visitor's own
    /// account: middleware that sets a cookie passes on the rest of theirs with it.
    fn the_builds(&self, name: &HeaderName) -> bool {
        self.by_build.contains(name) && *name != header::COOKIE && *name != header::AUTHORIZATION
    }
}

/// `headers` as one text, a line for each: no two sets of them are written the same, as no value holds a line's end.
fn written_out<'a>(headers: impl Iterator<Item = (&'a HeaderName, &'a HeaderValue)>) -> String {
    let mut lines: Vec<(&HeaderName, &HeaderValue)> = headers.collect();
    // Those of one name stay in the order they came: a function may read the first, or the last.
    lines.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    lines.iter().map(|(name, value)| format!("{name}: {}\n", value.as_bytes().escape_ascii())).collect()
}
