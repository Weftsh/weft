//! What a server keeps of a project, read from its router with a grant the control plane signs, good for five
//! minutes, with the key its routers check share links with: a whole log (decision 0085) or full metrics (decision
//! 0099). Each kind of grant is a different shape (`kind`) from the other, a preview grant and a share link, so none
//! is read as another.

use serde::{Deserialize, Serialize};
use weft_domain::Timestamp;

use crate::preview::{hex, unhex};

/// How long a grant lasts.
pub const ROUTER_GRANT_MS: u64 = 5 * 60_000;

/// What a grant opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The project's whole log.
    Logs,
    /// The project's full metrics.
    Metrics,
}

impl Kept {
    /// The grant's `kind`.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Logs => "log-grant",
            Self::Metrics => "metrics-grant",
        }
    }
}

/// What a grant says: this project's whole log or metrics, read on this host, until then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouterGrant {
    /// `log-grant` or `metrics-grant`.
    pub kind: String,
    pub project: String,
    pub host: String,
    /// Milliseconds since the Unix epoch.
    pub issued_at: u64,
    pub expires_at: u64,
}

impl RouterGrant {
    /// A grant for what `kept` names of `project`, on `host`, from `now` for `ROUTER_GRANT_MS`.
    #[must_use]
    pub fn new(kept: Kept, project: &str, host: &str, now: Timestamp) -> Self {
        let issued_at = now.as_millis();
        Self {
            kind: kept.kind().to_owned(),
            project: project.to_owned(),
            host: host.to_ascii_lowercase(),
            issued_at,
            expires_at: issued_at.saturating_add(ROUTER_GRANT_MS),
        }
    }

    /// `<hex JSON>.<hex signature>`, signed over the JSON's bytes.
    pub fn encode(&self, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        let signature = sign(&json);
        format!("{}.{}", hex(&json), hex(&signature))
    }

    /// The grant, if `verify` accepts its signature and it reads back as a grant for what `kept` names.
    pub fn decode(text: &str, kept: Kept, verify: impl FnOnce(&[u8], &[u8]) -> bool) -> Option<Self> {
        let (json, signature) = text.split_once('.')?;
        let (json, signature) = (unhex(json)?, unhex(signature)?);
        if !verify(&json, &signature) {
            return None;
        }
        serde_json::from_slice::<Self>(&json).ok().filter(|grant| grant.kind == kept.kind())
    }

    /// Whether it holds on `host` at `now`. One that says it lasts longer than any grant is made for was not made by
    /// a control plane.
    #[must_use]
    pub fn holds(&self, host: &str, now: Timestamp) -> bool {
        let now = now.as_millis();
        self.host.eq_ignore_ascii_case(host)
            && now < self.expires_at
            && self.expires_at.saturating_sub(self.issued_at) <= ROUTER_GRANT_MS
    }
}

/// One server's link to what it keeps of a project.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RouterLink {
    pub server: String,
    /// `https://<host>/.weft/logs?grant=…` or `https://<host>/.weft/metrics?grant=…`
    pub url: String,
    /// Milliseconds since the Unix epoch.
    pub expires_at: u64,
}

/// Never the link: whoever holds it reads what it opens.
impl std::fmt::Debug for RouterLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouterLink")
            .field("server", &self.server)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// What `logs.whole` and `metrics.full` answer: a link for each of the team's servers an app is routed on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RouterLinks {
    pub links: Vec<RouterLink>,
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
        let grant = RouterGrant::new(Kept::Logs, "prj_1", "Shop.Weft.Test", Timestamp::from_millis(1_000));
        let text = grant.encode(sign);
        let read = RouterGrant::decode(&text, Kept::Logs, verify).unwrap();
        assert_eq!(read, grant);
        assert!(read.holds("shop.weft.test", Timestamp::from_millis(1_000)));
        assert!(read.holds("SHOP.weft.test", Timestamp::from_millis(300_999)));
        assert!(!read.holds("shop.weft.test", Timestamp::from_millis(301_000)));
        assert!(!read.holds("main--shop.preview.test", Timestamp::from_millis(1_000)));
    }

    #[test]
    fn refuses_one_changed_or_signed_by_another() {
        let text = RouterGrant::new(Kept::Metrics, "prj_1", "shop.weft.test", Timestamp::from_millis(0))
            .encode(sign);
        assert_eq!(RouterGrant::decode(&text, Kept::Metrics, |_, _| false), None);
        let (json, signature) = text.split_once('.').unwrap();
        let other = RouterGrant::new(Kept::Metrics, "prj_2", "shop.weft.test", Timestamp::from_millis(0));
        let swapped = format!("{}.{signature}", hex(&serde_json::to_vec(&other).unwrap()));
        assert_eq!(RouterGrant::decode(&swapped, Kept::Metrics, verify), None, "{json}");
        assert_eq!(RouterGrant::decode("nonsense", Kept::Metrics, verify), None);
    }

    #[test]
    fn refuses_one_that_says_it_lasts_longer_than_any_is_made_for() {
        let mut grant = RouterGrant::new(Kept::Logs, "prj_1", "shop.weft.test", Timestamp::from_millis(0));
        grant.expires_at = 24 * 3_600_000;
        assert!(!grant.holds("shop.weft.test", Timestamp::from_millis(1)));
    }

    #[test]
    fn a_log_grant_never_opens_metrics_nor_a_metrics_grant_the_log() {
        let now = Timestamp::from_millis(0);
        let logs = RouterGrant::new(Kept::Logs, "prj_1", "shop.weft.test", now).encode(sign);
        let metrics = RouterGrant::new(Kept::Metrics, "prj_1", "shop.weft.test", now).encode(sign);
        assert_eq!(RouterGrant::decode(&logs, Kept::Metrics, verify), None);
        assert_eq!(RouterGrant::decode(&metrics, Kept::Logs, verify), None);
        assert!(RouterGrant::decode(&metrics, Kept::Metrics, verify).is_some());
    }

    #[test]
    fn is_never_read_as_a_share_link_or_a_preview_grant_nor_either_as_it() {
        for kept in [Kept::Logs, Kept::Metrics] {
            let text =
                RouterGrant::new(kept, "prj_1", "shop.weft.test", Timestamp::from_millis(0)).encode(sign);
            assert_eq!(ShareLink::decode(&text, |_, _| true), None);
            assert_eq!(PreviewGrant::decode(&text, |_, _| true), None);
            let link = ShareLink {
                kind: ShareLink::KIND.to_owned(),
                project: "prj_1".to_owned(),
                issued_at: 0,
                expires_at: 1,
                id: None,
            };
            assert_eq!(RouterGrant::decode(&link.encode(sign), kept, |_, _| true), None);
        }
    }
}
