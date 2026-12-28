//! A request the router has let in, as the build and its app may see it: a type of its own, so nothing past sign-in can
//! be handed the visitor's own. The build is not trusted with what lets a visitor in. Anyone who can push a branch
//! writes its routes and its middleware, and a route that could read the bypass token, a share link or a session would
//! send it wherever its destination says. So before any of them reads the request, Weft's credentials are taken off it
//! and every name of the table in `names` that the visitor wrote; and what the router says itself (who signed in, the
//! address that asked, the function to run) is put on last, as the request leaves for the app, whatever the build's
//! transforms and middleware wrote there.

use std::net::SocketAddr;
use std::ops::Deref;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Uri, header};
use weft_contracts::{CALLER_HEADER, IDENTITY_HEADER};
use weft_domain::cloudflare::is_cloudflare;

use crate::firewall::{ThisServer, Visitor};
use crate::names::{self, Whose};
use crate::replaced::Unsent;
use crate::state::RouterState;

/// Who a request is from and how it came, as the router knows it.
pub(crate) struct Who<'a> {
    /// The host it is for.
    pub(crate) host: &'a str,
    /// Whether it came over HTTPS.
    pub(crate) secure: bool,
    /// The person sign-in let in (decision 0059).
    pub(crate) person: Option<&'a str>,
    /// The app that called, when a private network let it in (decision 0167).
    pub(crate) call: Option<crate::calls::Internal>,
}

/// Marks an uptime check (decision 0055), so that it stays one whatever the build's routes and middleware make of the
/// headers it came with.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Check;

/// See the module. Read as the request it is; its headers are the build's to change ([`Admitted::headers_mut`]), and
/// what the router says is in none of them until [`Admitted::into_request`].
pub(crate) struct Admitted {
    request: Request,
    told: Told,
}

/// What the router says itself on a request that leaves for the app.
#[derive(Clone)]
struct Told {
    /// Of the request: the address that asked, the host and scheme it asked by, the function to run.
    asked: HeaderMap,
    /// Who made it, in Weft's name: the person who signed in, or the app that called. Apart, as it is for the app's own
    /// code answering them, and a request of the router's own ([`Head`]) leaves it out.
    who: HeaderMap,
}

impl Deref for Admitted {
    type Target = Request;

    fn deref(&self) -> &Request {
        &self.request
    }
}

impl Admitted {
    /// `request`, let in, without what is the visitor's and Weft's alone, and with what the router says of `who`.
    pub(crate) fn of(state: &RouterState, who: Who<'_>, mut request: Request) -> Self {
        let kept = Kept::of(state, &request, who.call.is_some());
        let told = told(state, who, &request);
        if crate::serve::is_uptime_check(&request) {
            request.extensions_mut().insert(Check);
        }
        let headers = request.headers_mut();
        strip_credentials(headers);
        remove(headers, |whose| !kept.keeps(whose));
        // The build's routes and middleware read these as its app does; who signed in is for its app's code alone.
        for (name, value) in &told.asked {
            headers.insert(name, value.clone());
        }
        Self { request, told }
    }

    /// The headers, for the build's transforms and middleware to change.
    pub(crate) fn headers_mut(&mut self) -> &mut HeaderMap {
        self.request.headers_mut()
    }

    /// The headers as the conditions of the build's routes read them (decision 0150): as text, whatever is not text in
    /// one replaced there.
    pub(crate) fn readable(&self) -> Vec<(String, String)> {
        let read = |value: &HeaderValue| String::from_utf8_lossy(value.as_bytes()).into_owned();
        self.headers().iter().map(|(name, value)| (name.as_str().to_owned(), read(value))).collect()
    }

    /// For the function `name`, which the host that runs a build's functions reads.
    pub(crate) fn calling(mut self, name: HeaderValue) -> Self {
        self.told.asked.insert(names::FUNCTION_HEADER, name);
        self
    }

    /// The same, marked with `extension` for the router's own use.
    pub(crate) fn marked<E: Clone + Send + Sync + 'static>(mut self, extension: E) -> Self {
        self.request.extensions_mut().insert(extension);
        self
    }

    /// What a request of the router's own, made for this one, says: to a build's middleware, or to render a page. It
    /// names nobody unless [`Head::naming`] has it: a middleware may answer with a redirect to anywhere, and a page
    /// kept for everyone is nobody's.
    pub(crate) fn head(&self) -> Head {
        let mut headers = self.headers().clone();
        // The switch it may ask for is its own to make.
        headers.remove(header::UPGRADE);
        let told = Told { asked: self.told.asked.clone(), who: HeaderMap::new() };
        Head {
            headers,
            told,
            visitor: self.extensions().get().copied(),
            check: self.extensions().get().copied(),
            unsent: self.extensions().get().cloned(),
        }
    }

    /// The request as its app is sent it: what the router says in place of whatever else it carries by those names.
    pub(crate) fn into_request(self) -> Request {
        let Self { mut request, told } = self;
        let headers = request.headers_mut();
        remove(headers, |whose| matches!(whose, Whose::Weft | Whose::Router));
        // Each of the router's names is there once, so a map's own order serves.
        headers.extend(told.asked);
        headers.extend(told.who);
        request
    }
}

/// The headers, what the router says and whose request it is, for requests of the router's own.
#[derive(Clone)]
pub(crate) struct Head {
    headers: HeaderMap,
    told: Told,
    visitor: Option<Visitor>,
    check: Option<Check>,
    unsent: Option<Unsent>,
}

impl Head {
    /// The same with the headers `passed` passes.
    pub(crate) fn passing(mut self, passed: impl Fn(&str) -> bool) -> Self {
        let gone = self.headers.keys().filter(|name| !passed(name.as_str()));
        for name in gone.cloned().collect::<Vec<HeaderName>>() {
            self.headers.remove(name);
        }
        self
    }

    /// The same, naming who made `request` by each header `asked` for by its name.
    pub(crate) fn naming(mut self, request: &Admitted, asked: impl Fn(&str) -> bool) -> Self {
        let who = request.told.who.iter().filter(|(name, _)| asked(name.as_str()));
        self.told.who.extend(who.map(|(name, value)| (name.clone(), value.clone())));
        self
    }

    /// A request with this head and no body.
    pub(crate) fn request(&self, method: Method, uri: Uri) -> Admitted {
        let mut request = Request::new(Body::empty());
        *request.method_mut() = method;
        *request.uri_mut() = uri;
        request.headers_mut().clone_from(&self.headers);
        if let Some(visitor) = self.visitor {
            request.extensions_mut().insert(visitor);
        }
        if let Some(check) = self.check {
            request.extensions_mut().insert(check);
        }
        if let Some(unsent) = &self.unsent {
            request.extensions_mut().insert(unsent.clone());
        }
        Admitted { request, told: self.told.clone() }
    }
}

/// Which names of the table a request may keep, by where it came from.
struct Kept {
    this_server: bool,
    /// From a proxy the server trusts (`WEFT_TRUSTED_PROXIES`).
    proxied: bool,
    cloudflare: bool,
}

impl Kept {
    fn of(state: &RouterState, request: &Request, called: bool) -> Self {
        let peer = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|info| info.0.ip());
        // An app that calls another is no proxy, though it may share the address of one the server trusts.
        let peer = peer.filter(|_| !called);
        let trusted = |peer| state.trusted_proxies.iter().any(|range| range.contains(peer));
        Self {
            this_server: request.extensions().get::<ThisServer>().is_some(),
            proxied: peer.is_some_and(trusted),
            cloudflare: peer.is_some_and(is_cloudflare),
        }
    }

    const fn keeps(&self, whose: Whose) -> bool {
        match whose {
            Whose::Weft | Whose::Router | Whose::Nobody => false,
            Whose::Job => self.this_server,
            Whose::Proxy => self.proxied,
            Whose::Cloudflare => self.proxied || self.cloudflare,
        }
    }
}

/// What the router says to the app of `who` made `request`: who they are, by sign-in or as an app that called, the
/// address they asked from, by each name an app moved from Vercel reads it by, and what they asked and how.
fn told(state: &RouterState, who: Who<'_>, request: &Request) -> Told {
    let Who { host, secure, person, call } = who;
    let mut told = Told { asked: HeaderMap::new(), who: HeaderMap::new() };
    if let Some(identity) = person.and_then(|login| crate::identity::person(state, host, login)) {
        told.who.insert(IDENTITY_HEADER, identity);
    }
    if let Some(caller) = call.and_then(|call| call.header) {
        told.who.insert(CALLER_HEADER, caller);
    }
    let mut say = |name: &'static str, value: String| {
        if let Ok(value) = HeaderValue::try_from(value) {
            told.asked.insert(name, value);
        }
    };
    if let Some(Visitor(address)) = request.extensions().get::<Visitor>() {
        for name in [names::FORWARDED_FOR, names::VERCEL_FORWARDED_FOR, names::REAL_IP] {
            say(name, address.to_string());
        }
    }
    let (proto, usual) = if secure { ("https", 443) } else { ("http", 80) };
    let port = crate::entry::asked_host(request.headers()).and_then(|host| host.port()).unwrap_or(usual);
    say(names::FORWARDED_HOST, host.to_owned());
    say(names::FORWARDED_PROTO, proto.to_owned());
    say(names::FORWARDED_PORT, port.to_string());
    told
}

/// The headers without what opens a preview, which is no business of the build's or its app's.
pub(crate) fn strip_credentials(headers: &mut HeaderMap) {
    crate::cookies::take_ours(headers);
    remove(headers, |whose| whose == Whose::Weft);
}

/// Takes off each header of the table that `gone` says goes.
fn remove(headers: &mut HeaderMap, gone: impl Fn(Whose) -> bool) {
    let gone = headers.keys().filter(|name| names::whose(name.as_str()).is_some_and(&gone));
    for name in gone.cloned().collect::<Vec<HeaderName>>() {
        headers.remove(name);
    }
}

#[cfg(test)]
#[path = "admitted_tests.rs"]
mod tests;
