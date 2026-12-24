//! What the router writes on its server beside answering: its load report for the agent, each minute it counted
//! (decision 0099), and who it let in and refused (decision 0059). Each is written whatever became of the others, and
//! what could not be written is kept for the next turn: a folder that takes no file, or a disk full for a moment, once
//! lost every other project's minute too, and the agent the report it scales apps by.

use std::sync::PoisonError;

use weft_contracts::Upstreams;

use super::RouterState;

/// What went wrong with each of `writes`, by what was being written, in one error.
pub(crate) fn all_written<const N: usize>(writes: [(&str, std::io::Result<()>); N]) -> std::io::Result<()> {
    let failed: Vec<String> = writes
        .into_iter()
        .filter_map(|(what, written)| written.err().map(|error| format!("{what}: {error}")))
        .collect();
    if failed.is_empty() { Ok(()) } else { Err(std::io::Error::other(failed.join("; "))) }
}

impl RouterState {
    /// Writes what the router saw since the last report, for the agent (`<data>/load.json`): the newest routing
    /// table's apps and the generation of the newest upstreams, read with the counts while `choosing` is held, so
    /// the report is one moment for every replica chosen. Then each minute of the access log that has ended, beside it
    /// (`<data>/access/`).
    pub fn report_load(&self, at_ms: u64) -> std::io::Result<()> {
        // Minutes over are kept on the server before the report lets go of them (decision 0099).
        let now = self.clock.now().as_millis();
        let minutes = self.meter.keep_ended(&self.data_dir, now);
        let (mut report, tls_hosts) = {
            let table = self.routes.current(&self.data_dir.join("routes.json"));
            self.go_round(&table);
            // TLS hosts from this table, outside choosing (decision 0210); served apps only (decision 0071).
            let tls_hosts = Self::tls_hosts_from(&table);
            let served = table.every_route().filter(|r| crate::moving::served_here(r));
            let routed = served.map(|r| Upstreams::key(&r.project, &r.revision)).collect();
            self.upstreams.current(&self.data_dir.join("upstreams.json"));
            let _choosing = self.choosing.lock().unwrap_or_else(PoisonError::into_inner);
            let generation = self.upstreams.held().generation;
            let mut report = self.load.report(generation, at_ms, routed);
            report.holding = crate::moving::holding(&table);
            report.minutes = self.meter.report(self.clock.now().as_millis());
            if let Some(lifecycle) = &self.lifecycle {
                report.apps = lifecycle.seen();
            }
            (report, tls_hosts)
        };
        if let Some(certificates) = &self.certificates {
            report.tls = certificates.status(&tls_hosts, self.clock.now());
            // What this release does in `edge::to_pass`, and one before it does not.
            report.answers_sent_on_challenges = true;
        }
        let load = crate::load::write(&self.data_dir, &report);
        let access = self.access.write_closed(&self.data_dir, self.clock.now().as_millis());
        all_written([("the minutes it counted", minutes), ("load.json", load), ("the access log", access)])
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};
    use weft_adapter_fakes::TestCa;
    use weft_testkit::TempDir;

    use crate::{Certificates, RouterState};

    #[test]
    fn says_that_it_answers_challenges_sent_on_when_it_serves_tls_and_nothing_of_it_when_not() {
        let dir = TempDir::new("router-reporting");
        std::fs::write(dir.path().join("routes.json"), r#"{"routes": []}"#).unwrap();
        let said = |state: RouterState| {
            state.report_load(1_000).unwrap();
            let load = std::fs::read(dir.path().join("load.json")).unwrap();
            serde_json::from_slice::<Value>(&load).unwrap().get("answers_sent_on_challenges").cloned()
        };
        let certificates = Certificates::load(dir.path().join("certs"), TestCa::new().unwrap());
        let serves_tls = RouterState::new(dir.path()).with_tls(Arc::new(certificates));
        assert_eq!(said(serves_tls), Some(json!(true)));
        assert_eq!(said(RouterState::new(dir.path())), None, "it serves no TLS, so it answers no challenge");
    }
}
