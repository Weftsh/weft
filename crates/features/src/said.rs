//! What the agents of a run warn of, kept for a step that fails to say why. They run in this process, side by side, and
//! their projects have the same ids in every scenario (`prj_1`): what tells one's words from another's is the port.

use std::fmt::{Debug, Write as _};
use std::sync::{Mutex, PoisonError};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt as _};
use tracing_subscriber::{Layer, Registry};

/// One for the whole process. Under `cargo test` the tests share it with each other and with every scenario, so a test
/// that says something names ports no other test names, below those agents give apps (`weft_domain::APP_PORTS`).
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Has every thread heard, as `weft_testkit::heard_on_every_thread` does, and keeps what the agents warn of.
pub(crate) fn heard() {
    // A process that has a subscriber already is as it should be.
    let _ = tracing::subscriber::set_global_default(Registry::default().with(Agents));
}

/// What the agents have warned of so far that names `port`, the oldest first.
pub(crate) fn of_port(port: &str) -> Vec<String> {
    let said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    said.iter().filter(|line| line.contains(port)).cloned().collect()
}

struct Agents;

impl<S: Subscriber> Layer<S> for Agents {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let about = event.metadata();
        // The more a level says, the greater it is.
        if *about.level() > Level::WARN || !about.target().starts_with("weft_agent") {
            return;
        }
        let mut line = Line(String::new());
        event.record(&mut line);
        SAID.lock().unwrap_or_else(PoisonError::into_inner).push(line.0);
    }
}

/// An event's fields in one line: `message=... port=23193`.
struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let space = if self.0.is_empty() { "" } else { " " };
        let _ = write!(self.0, "{space}{field}={value:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(port: u16) {
        tracing::warn!(target: "weft_agent::starting", port, "taken");
    }

    fn late() {
        tracing::error!(target: "weft_agent::held", reason = "not on its PORT (10001) within 60s", "not run");
    }

    fn started() {
        tracing::info!(target: "weft_agent::starting", port = 10_001, "started");
    }

    fn the_router_warns() {
        tracing::warn!(target: "weft_router::callers", port = 10_001, "the router's");
    }

    #[test]
    fn keeps_what_an_agent_warns_of_on_any_thread_by_the_port_it_names() {
        heard();
        let all: [fn(); 5] = [|| taken(10_001), || taken(10_002), started, the_router_warns, late];
        for each in all {
            std::thread::spawn(each).join().unwrap();
        }
        let said =
            ["message=taken port=10001", "message=not run reason=\"not on its PORT (10001) within 60s\""];
        assert_eq!(of_port("10001"), said);
    }
}
