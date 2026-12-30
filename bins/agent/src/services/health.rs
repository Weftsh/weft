//! Whether a service listens: one look, which changes nothing.
//!
//! What it answers with a no are words of its own, never the service's: a team reads them.

use std::time::Duration;

use weft_contracts::ServiceCheck;
use weft_ports::Runtime;

/// How long one look may wait for the service, whatever that does.
const LIMIT: Duration = Duration::from_secs(2);
const USER_AGENT: &str = "weft-service-check/1.0";

const CANNOT_SAY: &str = "this server cannot tell whether it listens";
const DEAF: &str = "nothing listens on its port";
const UNKNOWN: &str = "this release of the agent does not know how to check it";
const NO_PATH: &str = "the path to ask it for does not start with /";
const NOT_2XX: &str = "it answered its check with something else than a 2xx";
const TOO_SLOW: &str = "it did not answer its check in 2 s";
const NO_ANSWER: &str = "it did not answer its check over HTTP";

/// Whether the service that `runtime` runs as `id` listens, or why it is not said to. `port` is the one on the
/// server's loopback that leads to it, not the one in its container that `check` names.
pub(crate) fn look(
    runtime: &dyn Runtime,
    id: &str,
    check: &ServiceCheck,
    port: u16,
) -> Result<(), &'static str> {
    match (check, runtime.listening(id)) {
        (ServiceCheck::Unknown, _) => Err(UNKNOWN),
        // Without a network of its own, another program could be what answers on that port.
        (_, None) => Err(CANNOT_SAY),
        // Never by connecting: what joins the two networks takes the connection, also when nothing listens inside, and
        // the port of a service that has stopped may since be another program's.
        (_, Some(false)) => Err(DEAF),
        (ServiceCheck::Tcp { .. }, Some(true)) => Ok(()),
        (ServiceCheck::Http { path, .. }, Some(true)) => ask(port, path),
    }
}

/// `GET path` at `port` on the loopback. Its body is left unread.
fn ask(port: u16, path: &str) -> Result<(), &'static str> {
    // Put after the port, anything else could name another host.
    if !path.starts_with('/') {
        return Err(NO_PATH);
    }
    let http: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        // The server's own proxy, if it has one, does not lead to its loopback.
        .proxy(None)
        .timeout_global(Some(LIMIT))
        // Made for this one call.
        .max_idle_connections(0)
        .build()
        .into();
    match http.get(format!("http://127.0.0.1:{port}{path}")).header("user-agent", USER_AGENT).call() {
        Ok(answer) if answer.status().is_success() => Ok(()),
        Ok(_) => Err(NOT_2XX),
        Err(ureq::Error::Timeout(_)) => Err(TOO_SLOW),
        // Its words may be the service's, so they are not passed on.
        Err(_) => Err(NO_ANSWER),
    }
}

#[cfg(test)]
#[path = "health_tests.rs"]
mod tests;
