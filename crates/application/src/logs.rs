//! A project's log stream: lines the agents send, redacted on the server before they leave it, kept by the
//! control plane, read by `weft logs` and the MCP tool; and each build's output, kept with its deployment and
//! read by `weft deployments logs`.

use std::collections::BTreeMap;

use weft_domain::{PLAIN_VARIABLES, ProjectId, RevisionId, SiteProgram, Text, Timestamp};
use weft_ports::{KEPT_BUILD_LINES, LogLine, LogStore, LogStoreError, NewLogLine};

/// Values shorter than this are not redacted: a variable set to `1` or `true` would blank half the log.
pub const SHORTEST_REDACTED: usize = 6;
/// The most lines one agent call may send.
pub const MAX_LINES_PER_BATCH: usize = 1_000;
/// The longest line kept; longer ones are cut.
pub const MAX_LINE_LEN: usize = 4_096;
/// The most lines one read returns.
pub const MAX_LINES_PER_READ: usize = 1_000;

/// `text` with every occurrence of the given values replaced by `[redacted]`, and of each line of one that has several:
/// logs are sent line by line, so a private key or a certificate is never whole in what is redacted. Where two overlap,
/// one `[redacted]` stands for both, so neither is left half shown.
pub fn redact<'a>(text: &str, values: impl IntoIterator<Item = &'a str>) -> String {
    let words = values.into_iter().flat_map(told_by);
    hide(text, words.flat_map(|word| starts_of(text, word).map(|at| (at, at + word.len()))).collect())
}

/// `text` with `value` replaced by `[redacted]` wherever it begins, by as much of it as is there: for what was cut short,
/// which can end inside the value and have something else after it. Fewer than [`SHORTEST_REDACTED`] bytes of it stay.
pub fn redact_cut(text: &str, value: &str) -> String {
    let begins = value.get(..value.ceil_char_boundary(SHORTEST_REDACTED)).unwrap_or(value);
    if begins.len() < SHORTEST_REDACTED {
        return text.to_owned();
    }
    let there = |at: usize| {
        let same = text
            .get(at..)
            .unwrap_or_default()
            .chars()
            .zip(value.chars())
            .take_while(|(said, own)| said == own);
        (at, at + same.map(|(said, _)| said.len_utf8()).sum::<usize>())
    };
    hide(text, starts_of(text, begins).map(there).collect())
}

/// Where `word`, which is not empty, stands in `text`, also where one begins inside another.
fn starts_of<'t>(text: &'t str, word: &'t str) -> impl Iterator<Item = usize> + 't {
    let next = word.chars().next().map_or(1, char::len_utf8);
    let mut from = 0;
    std::iter::from_fn(move || {
        let at = from + text.get(from..)?.find(word)?;
        from = at + next;
        Some(at)
    })
}

/// `text` with one `[redacted]` for each of the stretches `found`, from a byte up to another, that overlap or stand alone.
fn hide(text: &str, mut found: Vec<(usize, usize)>) -> String {
    found.sort_unstable();
    let (mut said, mut end) = (String::with_capacity(text.len()), 0);
    for (starts, ends) in found {
        if starts >= end {
            said.push_str(text.get(end..starts).unwrap_or_default());
            said.push_str("[redacted]");
        }
        end = end.max(ends);
    }
    said.push_str(text.get(end..).unwrap_or_default());
    said
}

/// What gives `value` away: itself, and each of its lines when it has several, but for the lines that open and close a
/// PEM block, which say only what it is.
fn told_by(value: &str) -> impl Iterator<Item = &str> {
    let lines = value.contains('\n').then(|| value.lines().map(str::trim)).into_iter().flatten();
    let lines = lines.filter(|line| !opens_or_closes_a_block(line));
    std::iter::once(value).chain(lines).filter(|word| word.len() >= SHORTEST_REDACTED)
}

/// `-----BEGIN CERTIFICATE-----` and the like, with nothing but its words between the dashes.
fn opens_or_closes_a_block(line: &str) -> bool {
    let words = line.strip_prefix("-----").and_then(|rest| rest.strip_suffix("-----"));
    let words = words.and_then(|words| words.strip_prefix("BEGIN ").or_else(|| words.strip_prefix("END ")));
    words
        .is_some_and(|words| words.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' '))
}

/// The values of a build's variables that are secrets: all of them but those the platform gives that are no
/// secret (where the API is, the project's name) and the release a site's program is fetched at (`HUGO_VERSION`,
/// `ZOLA_VERSION`, decision 0157), which a log may show. A value another variable holds too is still a secret.
pub fn secrets(env: &BTreeMap<String, String>) -> impl Iterator<Item = &str> {
    let plain = |name: &str| {
        PLAIN_VARIABLES.contains(&name) || SiteProgram::ALL.iter().any(|program| program.variable() == name)
    };
    env.iter().filter(move |(name, _)| !plain(name)).map(|(_, value)| value.as_str())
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
    /// Keeps what an agent sent at `now`, each line cut to `MAX_LINE_LEN`, and none from a time yet to come.
    pub async fn record(
        &self,
        project: &ProjectId,
        lines: Vec<NewLogLine>,
        now: Timestamp,
    ) -> Result<(), LogsError> {
        if lines.len() > MAX_LINES_PER_BATCH {
            return Err(LogsError::TooMany);
        }
        let lines = lines
            .into_iter()
            .map(|line| NewLogLine {
                text: Text::<MAX_LINE_LEN>::from(line.text).into(),
                at: Timestamp::told(line.at.as_millis(), now),
                ..line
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

    /// A deployment's build output, oldest first: its newest `limit` lines, or the first `limit` after `after`.
    /// Without a limit, the whole of what is kept.
    pub async fn build_log(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        after: Option<u64>,
        limit: Option<usize>,
    ) -> Result<Vec<LogLine>, LogsError> {
        let limit = limit.unwrap_or(KEPT_BUILD_LINES).clamp(1, KEPT_BUILD_LINES);
        let Some(after) = after else {
            let mut all = self.store.build_log(project, revision.as_str(), 0, KEPT_BUILD_LINES).await?;
            return Ok(all.split_off(all.len().saturating_sub(limit)));
        };
        Ok(self.store.build_log(project, revision.as_str(), after, limit).await?)
    }

    /// What one process printed after `after`, oldest first, at most `limit` lines, and where to read from next:
    /// past every line read, the process's own and the others it passed over, so a reader following it reads
    /// each line of the stream once. A run's output is read this way (decision 0083).
    pub async fn of_process(
        &self,
        project: &ProjectId,
        process: &str,
        after: u64,
        limit: usize,
    ) -> Result<(Vec<LogLine>, u64), LogsError> {
        let (limit, mut next, mut found) = (limit.clamp(1, MAX_LINES_PER_READ), after, Vec::new());
        // The stream keeps `KEPT_LOG_LINES`, so this reads a handful of pages at most.
        loop {
            let page = self.store.after(project, next, MAX_LINES_PER_READ).await?;
            let full = page.len() == MAX_LINES_PER_READ;
            for line in page {
                next = line.seq;
                if line.process == process {
                    found.push(line);
                    if found.len() == limit {
                        return Ok((found, next));
                    }
                }
            }
            if !full {
                return Ok((found, next));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::MemoryLogs;
    use weft_testkit::block_on;

    use super::*;

    /// 14:03 on 2 December 2026.
    const NOW: Timestamp = Timestamp::from_millis(1_796_220_185_123);

    #[test]
    fn redacts_every_value_longest_first_and_leaves_short_ones() {
        let values = ["postgres://admin:hunter2@db/shop", "hunter2", "1"];
        assert_eq!(
            redact("connecting to postgres://admin:hunter2@db/shop (password hunter2), retry 1", values),
            "connecting to [redacted] (password [redacted]), retry 1"
        );
        assert_eq!(redact("nothing secret", values), "nothing secret");
    }

    /// A private key as a variable holds it, and as `node` prints one: a line at a time, or on one line as JSON.
    #[test]
    fn redacts_each_line_of_a_value_with_several() {
        let key = "-----BEGIN SECRET KEY-----\nMIIEvQIBADANBgkqhkiG9w0\r\n  BAQEFAASCBKcwggSjAgEA\nAoIB\n-----END SECRET KEY-----\n";
        let printed: Vec<String> = key.lines().map(|line| redact(line, [key])).collect();
        assert_eq!(
            printed,
            ["-----BEGIN SECRET KEY-----", "[redacted]", "  [redacted]", "AoIB", "-----END SECRET KEY-----"]
        );
        assert_eq!(redact(&format!("key: {key}!"), [key]), "key: [redacted]!", "whole, it goes whole");
        let json = r#"{"key":"-----BEGIN SECRET KEY-----\nMIIEvQIBADANBgkqhkiG9w0\n"}"#;
        assert!(!redact(json, [key]).contains("MIIEvQIBADANBgkqhkiG9w0"));
        // What looks like the line that opens a block and holds more is a line like any other.
        let folded = "-----BEGIN KEY-----MIIEvQIBADAN-----END KEY-----";
        assert_eq!(redact(folded, [format!("first line\n{folded}").as_str()]), "[redacted]");
    }

    #[test]
    fn leaves_neither_of_two_overlapping_values_half_shown() {
        assert_eq!(redact("abcdef-ghijkl-mnopqr.", ["abcdef-ghijkl", "ghijkl-mnopqr"]), "[redacted].");
        assert_eq!(redact("abcabcabcd", ["abcabc"]), "[redacted]d");
        assert_eq!(redact("secretsecret", ["secret"]), "[redacted][redacted]");
        assert_eq!(redact("é: pässwörd é", ["pässwörd"]), "é: [redacted] é");
    }

    #[test]
    fn hides_as_much_of_a_cut_value_as_is_there_whatever_follows_it() {
        let hidden = |text: &str| redact_cut(text, "abcdefab-0123");
        assert_eq!(hidden("abcdefab-0123, abcdefab-01! abcdef"), "[redacted], [redacted]! [redacted]");
        assert_eq!(hidden("abcde and 0123"), "abcde and 0123", "too little of it to know it by");
        // Cut after `abcdef`, and followed by the whole of it: the `ab` they share is part of both.
        assert_eq!(hidden("abcdefabcdefab-0123."), "[redacted].");
        assert_eq!(redact_cut("pässwörd-é-1", "pässwörd-é-2"), "[redacted]1");
        assert_eq!(
            redact_cut("a: abcdeé-secret", "abcdeé-secret"),
            "a: [redacted]",
            "a character over the sixth byte"
        );
        assert_eq!(redact_cut("abc", "abc"), "abc", "too short to hide, as for `redact`");
    }

    proptest::proptest! {
        /// Whatever a process prints of its secrets, together or a line at a time, no line of one is left in any line
        /// the agent sends: the letters are few, so values repeat, overlap and hold one another.
        #[test]
        fn leaves_no_line_of_a_secret_in_any_line_that_is_sent(
            values in proptest::collection::vec("[abc]{0,9}(\n[abc]{0,9}){0,3}", 1..4),
            around in proptest::collection::vec("[abc \n]{0,12}", 5),
        ) {
            let printed: String = around.iter().zip(values.iter().cycle()).flat_map(|(a, v)| [a.as_str(), v]).collect();
            let secrets = || values.iter().map(String::as_str);
            for sent in printed.lines().map(|line| redact(line, secrets())) {
                for secret in values.iter().flat_map(|value| value.lines()).filter(|l| l.len() >= SHORTEST_REDACTED) {
                    proptest::prop_assert!(!sent.contains(secret), "{sent:?} shows {secret:?}");
                }
            }
        }
    }

    #[test]
    fn leaves_the_release_a_sites_program_is_fetched_at_unless_a_secret_holds_it_too() {
        let mut env = BTreeMap::from([
            ("HUGO_VERSION".to_owned(), "0.139.0".to_owned()),
            ("ZOLA_VERSION".to_owned(), "0.19.1".to_owned()),
            ("DATABASE_URL".to_owned(), "postgres://secret".to_owned()),
        ]);
        let line = "Hugo 0.139.0 and Zola 0.19.1, fetched from github.com, for postgres://secret";
        assert_eq!(
            redact(line, secrets(&env)),
            "Hugo 0.139.0 and Zola 0.19.1, fetched from github.com, for [redacted]"
        );
        env.insert("PIN".to_owned(), "0.19.1".to_owned());
        assert_eq!(
            redact(line, secrets(&env)),
            "Hugo 0.139.0 and Zola [redacted], fetched from github.com, for [redacted]"
        );
    }

    #[test]
    fn redacts_an_apps_key_and_leaves_where_the_api_is_and_its_projects_name() {
        let env = BTreeMap::from([
            ("WEFT_TOKEN".to_owned(), "wak1.team_a.storefront.production.00ab".to_owned()),
            ("WEFT_API_URL".to_owned(), "https://cp.example.com".to_owned()),
            ("WEFT_PROJECT".to_owned(), "storefront".to_owned()),
            ("SESSION_SECRET".to_owned(), "correct horse".to_owned()),
        ]);
        let line = "storefront queued at https://cp.example.com with wak1.team_a.storefront.production.00ab";
        assert_eq!(
            redact(line, secrets(&env)),
            "storefront queued at https://cp.example.com with [redacted]"
        );
        assert_eq!(redact("correct horse", secrets(&env)), "[redacted]");
    }

    #[test]
    fn reads_one_process_through_the_stream_and_where_to_read_from_next() {
        let store = MemoryLogs::default();
        let logs = Logs { store: &store };
        let shop = ProjectId::parse("prj_shop").unwrap();
        let line = |process: &str, text: &str| NewLogLine {
            revision: "rev_1".to_owned(),
            process: process.to_owned(),
            at: Timestamp::from_millis(1),
            text: text.to_owned(),
        };
        let mut lines: Vec<_> = (0..1500).map(|n| line("web", &format!("GET /{n}"))).collect();
        lines.insert(10, line("run:run_1", "migrating"));
        lines.push(line("run:run_1", "done"));
        lines.push(line("web", "GET /last"));
        for batch in lines.chunks(MAX_LINES_PER_BATCH) {
            block_on(logs.record(&shop, batch.to_vec(), NOW)).unwrap();
        }
        let (read, next) = block_on(logs.of_process(&shop, "run:run_1", 0, 100)).unwrap();
        let texts: Vec<_> = read.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["migrating", "done"]);
        let last = block_on(store.tail(&shop, 1)).unwrap();
        assert_eq!(
            next, last[0].seq,
            "past the web lines after its last, which a follower never reads again"
        );
        let (first, after_first) = block_on(logs.of_process(&shop, "run:run_1", 0, 1)).unwrap();
        assert_eq!((first.len(), after_first), (1, read[0].seq));
        let (rest, _) = block_on(logs.of_process(&shop, "run:run_1", after_first, 100)).unwrap();
        assert_eq!(rest.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["done"]);
        assert_eq!(block_on(logs.of_process(&shop, "run:run_1", next, 100)).unwrap(), (Vec::new(), next));
    }

    #[test]
    fn cuts_long_lines_and_refuses_floods() {
        let store = MemoryLogs::default();
        let logs = Logs { store: &store };
        let shop = ProjectId::parse("prj_shop").unwrap();
        let long = weft_testkit::log_store::line(&"é".repeat(MAX_LINE_LEN), 1);
        block_on(logs.record(&shop, vec![long], NOW)).unwrap();
        let kept = block_on(logs.read(&shop, None, 10)).unwrap();
        assert!(kept[0].text.len() <= MAX_LINE_LEN && kept[0].text.chars().all(|c| c == 'é'));
        let flood = (0..=MAX_LINES_PER_BATCH).map(|n| weft_testkit::log_store::line("x", n as u64)).collect();
        assert_eq!(block_on(logs.record(&shop, flood, NOW)), Err(LogsError::TooMany));
    }

    #[test]
    fn keeps_a_line_from_a_time_yet_to_come_as_printed_now() {
        let store = MemoryLogs::default();
        let logs = Logs { store: &store };
        let shop = ProjectId::parse("prj_shop").unwrap();
        // Past what a browser's Date holds, whose `toISOString` throws.
        let ahead = weft_testkit::log_store::line("hello", 8_640_000_000_000_001);
        let earlier = weft_testkit::log_store::line("sent once back online", 1_796_133_785_123);
        block_on(logs.record(&shop, vec![ahead, earlier], NOW)).unwrap();
        let kept = block_on(logs.read(&shop, None, 10)).unwrap();
        let times: Vec<_> = kept.iter().map(|line| line.at.as_millis()).collect();
        assert_eq!(times, [NOW.as_millis(), 1_796_133_785_123]);
    }

    #[test]
    fn reads_a_whole_build_log_at_once() {
        let store = MemoryLogs::default();
        let logs = Logs { store: &store };
        let shop = ProjectId::parse("prj_shop").unwrap();
        let revision = RevisionId::parse("rev_1").unwrap();
        for start in (0..KEPT_BUILD_LINES).step_by(MAX_LINES_PER_BATCH) {
            let batch = (start..start + MAX_LINES_PER_BATCH)
                .map(|n| weft_testkit::log_store::build_line("rev_1", &format!("line {n}"), n as u64))
                .collect();
            block_on(logs.record(&shop, batch, NOW)).unwrap();
        }
        let all = block_on(logs.build_log(&shop, &revision, None, None)).unwrap();
        assert_eq!(all.len(), KEPT_BUILD_LINES, "more than a stream's read, in one");
        let texts = |lines: Vec<LogLine>| lines.into_iter().map(|l| l.text).collect::<Vec<_>>();
        let next = block_on(logs.build_log(&shop, &revision, Some(all[9].seq), Some(0))).unwrap();
        assert_eq!(texts(next), ["line 10"]);
        let newest = block_on(logs.build_log(&shop, &revision, None, Some(2))).unwrap();
        assert_eq!(texts(newest), [KEPT_BUILD_LINES - 2, KEPT_BUILD_LINES - 1].map(|n| format!("line {n}")));
    }
}
