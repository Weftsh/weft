//! A project's whole log (decision 0085): kept on each server that printed it, and read from that server's router
//! with a grant the control plane signs (`router_grant`).

use weft_domain::Timestamp;

use crate::AgentLogLine;

/// Where a server's router answers a whole log, on any host it routes.
pub const WHOLE_LOG_PATH: &str = "/.weft/logs";

/// Where, under a server's data directory, each project's whole log is kept: `logs/<project>/<ms>.jsonl`.
pub const WHOLE_LOG_DIR: &str = "logs";

/// A line of a whole log as the router answers it: `<time> <process> <text>`.
pub fn whole_log_line(line: &AgentLogLine) -> String {
    format!("{} {} {}", Timestamp::from_millis(line.at).iso8601(), line.process, line.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_line_with_its_time_and_process() {
        let line = AgentLogLine {
            project: "prj_1".to_owned(),
            revision: "rev_1".to_owned(),
            process: "web".to_owned(),
            at: 1_796_220_185_123,
            text: "listening on 3000".to_owned(),
        };
        assert_eq!(whole_log_line(&line), "2026-12-02T14:03:05.123Z web listening on 3000");
    }
}
