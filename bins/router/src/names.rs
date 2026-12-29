//! Every header name the router trusts, sets or keeps to itself, in one table, with whose word each is. An app reads
//! these as the platform's: who signed in, which address asked, whether it was over HTTPS. A visitor can write any
//! name at all, so a name the router forgets to take off is a name anyone can answer for. The rest of the router
//! names them only from here (the Rust rule pack's `router-header-named-apart` holds it), and a request to an app
//! carries them only as the table says (`admitted`).
//!
//! A header a library reads for something only a platform knows (the visitor's address, above all) joins the table.

use weft_contracts::{
    BYPASS_HEADER, CALLER_HEADER, FROZEN_HEADER, IDENTITY_HEADER, LOCAL_KEY_HEADER, SET_BYPASS_COOKIE_HEADER,
};
use weft_domain::cloudflare::CONNECTING_IP;

/// Names the function to run to the host that runs a build's functions.
pub(crate) const FUNCTION_HEADER: &str = "x-weft-function";

/// The header a call carries over the channel between routers: the revision whose app made it, which the router it
/// reaches believes only from the server that runs that revision, by its own table.
pub(crate) const HOP_CALLER: &str = "x-weft-hop-caller";

/// The header a visitor's request carries over the channel when the router at an app's old server or an edge server
/// sends it on: the visitor's address, which the router it reaches believes only from a server its table says forwards
/// to it, by the key it proved itself with.
pub(crate) const HOP_VISITOR: &str = "x-weft-hop-visitor";

/// Beside `HOP_VISITOR`: `https` when the visitor came over TLS, else `http`.
pub(crate) const HOP_PROTO: &str = "x-weft-hop-proto";

/// On an answer over the channel, to a call that crossed to the server its app moved off (`crossing`): the id of the
/// server it moved to. The router that sent the call takes it off, and any an app says itself is taken off where that
/// app runs.
pub(crate) const HOP_MOVED: &str = "x-weft-hop-moved";

/// On a request over the channel: the app that connects to a service on the server it reaches, and which service
/// (`services_across`), as the router that sends it asks and none passes on. On the answer: why it is refused.
pub(crate) const HOP_SERVICE: &str = "x-weft-hop-service";

/// Marks an authority's challenge another of the app's routers sent on here, which goes no further: forged, it only
/// keeps a challenge where it landed.
pub(crate) const CHALLENGE_SENT_ON: &str = "x-weft-challenge-sent-on";

/// Names the background job a delivery is for, which the agent sends with each (decision 0057), and which try it is.
pub(crate) const JOB_ID: &str = "x-weft-job-id";
pub(crate) const JOB_ATTEMPT: &str = "x-weft-job-attempt";

/// On an answer: how a prerendered function's was found, as Vercel says it (decision 0148).
pub(crate) const CACHE_HEADER: &str = "x-vercel-cache";

/// What the app is told of who asked and how: their address, by each name it is read by, and what they asked.
pub(crate) const FORWARDED_FOR: &str = "x-forwarded-for";
pub(crate) const VERCEL_FORWARDED_FOR: &str = "x-vercel-forwarded-for";
pub(crate) const REAL_IP: &str = "x-real-ip";
pub(crate) const FORWARDED_HOST: &str = "x-forwarded-host";
pub(crate) const FORWARDED_PROTO: &str = "x-forwarded-proto";
pub(crate) const FORWARDED_PORT: &str = "x-forwarded-port";

/// What a build's middleware steers the router with (`middleware`), in its answer: each begins with `MIDDLEWARE`.
pub(crate) const MIDDLEWARE: &str = "x-middleware-";
pub(crate) const MIDDLEWARE_NEXT: &str = "x-middleware-next";
pub(crate) const MIDDLEWARE_REWRITE: &str = "x-middleware-rewrite";
pub(crate) const MIDDLEWARE_OVERRIDE: &str = "x-middleware-override-headers";
pub(crate) const MIDDLEWARE_REQUEST: &str = "x-middleware-request-";

/// Whose word a header of the table is, and so what becomes of one a request brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Whose {
    /// Weft's own: what a visitor opens a preview with, and what the router tells the app in Weft's name. Taken off,
    /// and never read or written by the build's routes or middleware.
    Weft,
    /// The agent's, with a background job it delivers from this server: taken off any other request.
    Job,
    /// The router's word on the request itself: said in place of whatever came.
    Router,
    /// A platform's that Weft says nothing of, or another name for the visitor's address: taken off.
    Nobody,
    /// A proxy's in front of the router: kept from one the server trusts, else taken off.
    Proxy,
    /// Cloudflare's: kept on a connection from Cloudflare or a proxy the server trusts, else taken off.
    Cloudflare,
}

/// The names, whole.
const NAMED: [(&str, Whose); 37] = [
    (IDENTITY_HEADER, Whose::Weft),
    (CALLER_HEADER, Whose::Weft),
    (BYPASS_HEADER, Whose::Weft),
    (SET_BYPASS_COOKIE_HEADER, Whose::Weft),
    (LOCAL_KEY_HEADER, Whose::Weft),
    (FROZEN_HEADER, Whose::Weft),
    (FUNCTION_HEADER, Whose::Weft),
    (HOP_CALLER, Whose::Weft),
    (HOP_VISITOR, Whose::Weft),
    (HOP_PROTO, Whose::Weft),
    (HOP_MOVED, Whose::Weft),
    (HOP_SERVICE, Whose::Weft),
    (CHALLENGE_SENT_ON, Whose::Weft),
    (JOB_ID, Whose::Job),
    (JOB_ATTEMPT, Whose::Job),
    (FORWARDED_FOR, Whose::Router),
    (VERCEL_FORWARDED_FOR, Whose::Router),
    (REAL_IP, Whose::Router),
    (FORWARDED_HOST, Whose::Router),
    (FORWARDED_PROTO, Whose::Router),
    (FORWARDED_PORT, Whose::Router),
    ("x-matched-path", Whose::Nobody),
    // Every other name `request-ip`, which many apps find the visitor's address with, reads before or after
    // `x-forwarded-for`: a visitor's own would be believed.
    ("forwarded", Whose::Nobody),
    ("forwarded-for", Whose::Nobody),
    ("x-forwarded", Whose::Nobody),
    ("x-client-ip", Whose::Nobody),
    ("x-cluster-client-ip", Whose::Nobody),
    ("true-client-ip", Whose::Nobody),
    ("fastly-client-ip", Whose::Nobody),
    ("x-appengine-user-ip", Whose::Nobody),
    ("x-azure-clientip", Whose::Nobody),
    ("fly-client-ip", Whose::Nobody),
    ("do-connecting-ip", Whose::Nobody),
    (CONNECTING_IP, Whose::Cloudflare),
    ("cf-connecting-ipv6", Whose::Cloudflare),
    ("cf-pseudo-ipv4", Whose::Cloudflare),
    ("cf-ipcountry", Whose::Cloudflare),
];

/// How the other names begin that are somebody's to say: Vercel's own, its older ones, what Next.js's server and its
/// middleware say to each other (a visitor's `x-middleware-subrequest` once skipped an app's middleware altogether,
/// CVE-2025-29927), and what a proxy says.
const BEGINNING: [(&str, Whose); 4] = [
    ("x-vercel-", Whose::Nobody),
    ("x-now-", Whose::Nobody),
    (MIDDLEWARE, Whose::Nobody),
    ("x-forwarded-", Whose::Proxy),
];

/// Names that begin so and are a caller's to send all the same: the signature on Vercel's webhooks, and what
/// Next.js's own router in the browser says of a prefetch.
const ANYONES: [&str; 2] = ["x-vercel-signature", "x-middleware-prefetch"];

/// Whose word the header `name`, in lower case as every request's are, is; none for one anybody may send.
pub(crate) fn whose(name: &str) -> Option<Whose> {
    if ANYONES.contains(&name) {
        return None;
    }
    let whole = NAMED.iter().find(|(named, _)| *named == name);
    whole.or_else(|| BEGINNING.iter().find(|(start, _)| name.starts_with(start))).map(|(_, whose)| *whose)
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
