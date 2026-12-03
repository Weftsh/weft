use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::Found;
use weft_ports::UptimeProbe;

use crate::lock;

/// Checks of one host in memory, `checks.example.com`, whose paths answer the statuses a test gives them (404
/// otherwise). Like the real probe it follows no redirect, refuses private addresses (here by their look alone)
/// and finds no answer anywhere else.
#[derive(Debug, Default)]
pub struct CannedProbe {
    answers: Mutex<BTreeMap<String, u16>>,
    asked: Mutex<Vec<String>>,
}

impl CannedProbe {
    pub const BASE: &'static str = "https://checks.example.com";

    /// From now on, `path` answers `status`.
    pub fn answer(&self, path: &str, status: u16) {
        lock(&self.answers).insert(path.to_owned(), status);
    }

    /// Every URL checked, in order.
    pub fn asked(&self) -> Vec<String> {
        lock(&self.asked).clone()
    }
}

impl UptimeProbe for CannedProbe {
    async fn check(&self, url: &str) -> Found {
        lock(&self.asked).push(url.to_owned());
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let (host, path) = rest.split_once('/').map_or((rest, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
        let private = ["10.", "127.", "169.254.", "192.168.", "localhost"];
        if private.iter().any(|p| host.starts_with(p)) {
            return Found::Failed { why: format!("{host} is a private address"), took_ms: 0 };
        }
        if host != "checks.example.com" {
            return Found::Failed { why: "connection refused".to_owned(), took_ms: 1 };
        }
        let status = lock(&self.answers).get(&path).copied().unwrap_or(404);
        Found::Answered { status, took_ms: 3 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fake answers as the contract's canned host does.
    fn canned_host() -> CannedProbe {
        let probe = CannedProbe::default();
        for path in ["/", "/agent", "/broken", "/moved"] {
            probe.answer(path, weft_testkit::uptime_probe::canned_check(path).0);
        }
        probe
    }

    weft_testkit::uptime_probe_contract!(((canned_host(), CannedProbe::BASE.to_owned()), ()));
}
