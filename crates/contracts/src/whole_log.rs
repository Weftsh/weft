//! A project's whole log (decision 0085): kept on each server that printed it, and read from that server's router
//! with a grant the control plane signs, good for five minutes, with the key its routers check share links with. A
//! grant is a different shape (`kind`) from a preview grant or a share link, so none is read as another.

use serde::{Deserialize, Serialize};
use weft_domain::Timestamp;

use crate::AgentLogLine;
use crate::preview::{hex, unhex};

/// Where a server's router answers a whole log, on any host it routes.
pub const WHOLE_LOG_PATH: &str = "/.weft/logs";

/// Where, under a server's data directory, each project's whole log is kept: `logs/<project>/<ms>.jsonl`.
pub const WHOLE_LOG_DIR: &str = "logs";

/// How long a grant lasts.
pub const WHOLE_LOG_GRANT_MS: u64 = 5 * 60_000;

/// What a grant says: this project's whole log, read on this host, until then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogGrant {
    /// Always `log-grant`.
    pub kind: String,
    pub project: String,
    pub host: String,
    /// Milliseconds since the Unix epoch.
    pub issued_at: u64,
    pub expires_at: u64,
}

impl LogGrant {
    pub const KIND: &str = "log-grant";

    /// A grant for `project`'s whole log on `host`, from `now` for `WHOLE_LOG_GRANT_MS`.
    pub fn new(project: &str, host: &str, now: Timestamp) -> Self {
        let issued_at = now.as_millis();
        Self {
            kind: Self::KIND.to_owned(),
            project: project.to_owned(),
            host: host.to_ascii_lowercase(),
            issued_at,
            expires_at: issued_at.saturating_add(WHOLE_LOG_GRANT_MS),
        }
    }

    /// `<hex JSON>.<hex signature>`, signed over the JSON's bytes.
    pub fn encode(&self, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        let signature = sign(&json);
        format!("{}.{}", hex(&json), hex(&signature))
    }

    /// The grant, if `verify` accepts its signature and it reads back as a log grant.
    pub fn decode(text: &str, verify: impl FnOnce(&[u8], &[u8]) -> bool) -> Option<Self> {
        let (json, signature) = text.split_once('.')?;
        let (json, signature) = (unhex(json)?, unhex(signature)?);
        if !verify(&json, &signature) {
            return None;
        }
        serde_json::from_slice::<Self>(&json).ok().filter(|grant| grant.kind == Self::KIND)
    }

    /// Whether it holds on `host` at `now`. One that says it lasts longer than any grant is made for was not made by
    /// a control plane.
    pub fn holds(&self, host: &str, now: Timestamp) -> bool {
        let now = now.as_millis();
        self.host.eq_ignore_ascii_case(host)
            && now < self.expires_at
            && self.expires_at.saturating_sub(self.issued_at) <= WHOLE_LOG_GRANT_MS
    }
}

/// A line of a whole log as the router answers it: `<time> <process> <text>`.
pub fn whole_log_line(line: &AgentLogLine) -> String {
    format!("{} {} {}", Timestamp::from_millis(line.at).iso8601(), line.process, line.text)
}

/// One server's link to a project's whole log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WholeLogLink {
    pub server: String,
    /// `https://<host>/.weft/logs?grant=…`
    pub url: String,
    /// Milliseconds since the Unix epoch.
    pub expires_at: u64,
}

/// What `logs.whole` answers: a link for each of the team's servers an app is routed on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WholeLogLinks {
    pub links: Vec<WholeLogLink>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PreviewGrant, ShareLink};

    fn sign(message: &[u8]) -> Vec<u8> {
        message.iter().rev().copied().collect()
    }

    fn verify(message: &[u8], tag: &[u8]) -> bool {
        sign(message) == tag
    }

    #[test]
    fn holds_on_its_own_host_until_it_runs_out() {
        let grant = LogGrant::new("prj_1", "Shop.Weft.Test", Timestamp::from_millis(1_000));
        let text = grant.encode(sign);
        let read = LogGrant::decode(&text, verify).unwrap();
        assert_eq!(read, grant);
        assert!(read.holds("shop.weft.test", Timestamp::from_millis(1_000)));
        assert!(read.holds("SHOP.weft.test", Timestamp::from_millis(300_999)));
        assert!(!read.holds("shop.weft.test", Timestamp::from_millis(301_000)));
        assert!(!read.holds("main--shop.preview.test", Timestamp::from_millis(1_000)));
    }

    #[test]
    fn refuses_one_changed_or_signed_by_another() {
        let text = LogGrant::new("prj_1", "shop.weft.test", Timestamp::from_millis(0)).encode(sign);
        assert_eq!(LogGrant::decode(&text, |_, _| false), None);
        let (json, signature) = text.split_once('.').unwrap();
        let other = LogGrant::new("prj_2", "shop.weft.test", Timestamp::from_millis(0));
        let swapped = format!("{}.{signature}", hex(&serde_json::to_vec(&other).unwrap()));
        assert_eq!(LogGrant::decode(&swapped, verify), None, "{json}");
        assert_eq!(LogGrant::decode("nonsense", verify), None);
    }

    #[test]
    fn refuses_one_that_says_it_lasts_longer_than_any_is_made_for() {
        let mut grant = LogGrant::new("prj_1", "shop.weft.test", Timestamp::from_millis(0));
        grant.expires_at = 24 * 3_600_000;
        assert!(!grant.holds("shop.weft.test", Timestamp::from_millis(1)));
    }

    #[test]
    fn is_never_read_as_a_share_link_or_a_preview_grant_nor_either_as_it() {
        let text = LogGrant::new("prj_1", "shop.weft.test", Timestamp::from_millis(0)).encode(sign);
        assert_eq!(ShareLink::decode(&text, |_, _| true), None);
        assert_eq!(PreviewGrant::decode(&text, |_, _| true), None);
        let link = ShareLink {
            kind: ShareLink::KIND.to_owned(),
            project: "prj_1".to_owned(),
            issued_at: 0,
            expires_at: 1,
        };
        assert_eq!(LogGrant::decode(&link.encode(sign), |_, _| true), None);
    }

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
