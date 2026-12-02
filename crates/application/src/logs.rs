//! A project's log stream: lines the agents send, redacted on the server before they leave it, kept by the
//! control plane, read by `weft logs` and the MCP tool.

use weft_domain::ProjectId;
use weft_ports::{LogLine, LogStore, LogStoreError, NewLogLine};

/// Values shorter than this are not redacted: a variable set to `1` or `true` would blank half the log.
pub const SHORTEST_REDACTED: usize = 6;
/// The most lines one agent call may send.
pub const MAX_LINES_PER_BATCH: usize = 1_000;
/// The longest line kept; longer ones are cut.
pub const MAX_LINE_LEN: usize = 4_096;
/// The most lines one read returns.
pub const MAX_LINES_PER_READ: usize = 1_000;

/// `text` with every occurrence of the given values replaced by `[redacted]`. The longest values go first,
/// so a value that contains another is not left half shown.
pub fn redact<'a>(text: &str, values: impl IntoIterator<Item = &'a str>) -> String {
    let mut values: Vec<&str> = values.into_iter().filter(|v| v.len() >= SHORTEST_REDACTED).collect();
    values.sort_by_key(|v| std::cmp::Reverse(v.len()));
    values.iter().fold(text.to_owned(), |text, value| text.replace(value, "[redacted]"))
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LogsError {
    #[error("at most {MAX_LINES_PER_BATCH} lines at a time")]
    TooMany,
    #[error("{0}")]
    Store(#[from] LogStoreError),
}

/// The ports the log use cases need.
#[derive(Debug)]
pub struct Logs<'a, S> {
    pub store: &'a S,
}

impl<S: LogStore> Logs<'_, S> {
    /// Keeps what an agent sent, each line cut to `MAX_LINE_LEN`.
    pub async fn record(&self, project: &ProjectId, lines: Vec<NewLogLine>) -> Result<(), LogsError> {
        if lines.len() > MAX_LINES_PER_BATCH {
            return Err(LogsError::TooMany);
        }
        let lines = lines
            .into_iter()
            .map(|mut line| {
                if line.text.len() > MAX_LINE_LEN {
                    let mut cut = MAX_LINE_LEN;
                    while !line.text.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    line.text.truncate(cut);
                }
                line
            })
            .collect();
        Ok(self.store.append(project, lines).await?)
    }

    /// The newest `limit` lines, or the lines after `after`, oldest first.
    pub async fn read(
        &self,
        project: &ProjectId,
        after: Option<u64>,
        limit: usize,
    ) -> Result<Vec<LogLine>, LogsError> {
        let limit = limit.clamp(1, MAX_LINES_PER_READ);
        Ok(match after {
            Some(seq) => self.store.after(project, seq, limit).await?,
            None => self.store.tail(project, limit).await?,
        })
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::MemoryLogs;
    use weft_testkit::block_on;

    use super::*;

    #[test]
    fn redacts_every_value_longest_first_and_leaves_short_ones() {
        let values = ["postgres://admin:hunter2@db/shop", "hunter2", "1"];
        assert_eq!(
            redact("connecting to postgres://admin:hunter2@db/shop (password hunter2), retry 1", values),
            "connecting to [redacted] (password [redacted]), retry 1"
        );
        assert_eq!(redact("nothing secret", values), "nothing secret");
    }

    #[test]
    fn cuts_long_lines_and_refuses_floods() {
        let store = MemoryLogs::default();
        let logs = Logs { store: &store };
        let shop = ProjectId::parse("prj_shop").unwrap();
        let long = weft_testkit::log_store::line(&"é".repeat(MAX_LINE_LEN), 1);
        block_on(logs.record(&shop, vec![long])).unwrap();
        let kept = block_on(logs.read(&shop, None, 10)).unwrap();
        assert!(kept[0].text.len() <= MAX_LINE_LEN && kept[0].text.chars().all(|c| c == 'é'));
        let flood = (0..=MAX_LINES_PER_BATCH).map(|n| weft_testkit::log_store::line("x", n as u64)).collect();
        assert_eq!(block_on(logs.record(&shop, flood)), Err(LogsError::TooMany));
    }
}
