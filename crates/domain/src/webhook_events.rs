//! Lifecycle event types a team may subscribe to for outbound Standard Webhooks (decision 0209).

use core::fmt;

/// The most subscriptions one team may hold.
pub const MOST_WEBHOOKS: usize = 20;

/// How long a control plane holds a delivery it claimed before another may claim it.
pub const WEBHOOK_LEASE: core::time::Duration = core::time::Duration::from_secs(2 * 60);

/// How long after it was raised a delivery whose POSTs keep failing is given up.
pub const WEBHOOK_GIVE_UP_AFTER: core::time::Duration = core::time::Duration::from_secs(24 * 60 * 60);

/// How long a POST to an endpoint may take.
pub const WEBHOOK_POST_WITHIN: core::time::Duration = core::time::Duration::from_secs(10);

/// Recent deliveries kept per endpoint for inspection (oldest past this are pruned).
pub const WEBHOOK_DELIVERIES_KEPT: usize = 100;

/// The most deliveries that wait for one endpoint, being sent or to be sent again: what a team with a receiver down for
/// a day has waiting many times over, and a bound on what one team keeps here and has every pass look through.
pub const MOST_WEBHOOK_DELIVERIES_WAITING: usize = 1_000;

/// The longest wait between two tries of a delivery.
const LONGEST_WAIT_MINUTES: u64 = 60;

/// A Weft lifecycle event a subscription may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WebhookEventType {
    DeployStarted,
    DeploySucceeded,
    DeployFailed,
    ServerOffline,
    ServerHygieneAlert,
    BackupCompleted,
}

impl WebhookEventType {
    pub const ALL: [Self; 6] = [
        Self::DeployStarted,
        Self::DeploySucceeded,
        Self::DeployFailed,
        Self::ServerOffline,
        Self::ServerHygieneAlert,
        Self::BackupCompleted,
    ];

    /// Those a webhook may ask for: each one something in Weft raises, held by a test of the control plane's. The rest
    /// are read from a webhook that asked for one while it was offered, and never sent.
    pub const OFFERED: [Self; 5] = [
        Self::DeployStarted,
        Self::DeploySucceeded,
        Self::DeployFailed,
        Self::ServerOffline,
        Self::ServerHygieneAlert,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DeployStarted => "deploy.started",
            Self::DeploySucceeded => "deploy.succeeded",
            Self::DeployFailed => "deploy.failed",
            Self::ServerOffline => "server.offline",
            Self::ServerHygieneAlert => "server.hygiene_alert",
            Self::BackupCompleted => "backup.completed",
        }
    }

    /// An event as it is kept. What a person names is read by `offered`.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.as_str() == text)
    }

    /// The event a person named for a webhook to ask for.
    pub fn offered(text: &str) -> Result<Self, WebhookEventRefused> {
        let event = Self::parse(text).ok_or_else(|| WebhookEventRefused::Unknown(text.to_owned()))?;
        if Self::OFFERED.contains(&event) { Ok(event) } else { Err(WebhookEventRefused::NeverSent(event)) }
    }

    /// The names of those a webhook may ask for, as a sentence lists them.
    pub fn names() -> String {
        Self::OFFERED.map(Self::as_str).join(", ")
    }

    /// The message that says this event happened to `about` (a deployment, a server and when): one name for it however
    /// often it is told, so an endpoint is queued it once, and a receiver that is sent it twice can tell.
    pub fn message_id(self, about: &str) -> String {
        let plain = |c: char| if c.is_ascii_alphanumeric() { c } else { '_' };
        format!("msg_{}_{}", self.as_str(), about).chars().map(plain).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebhookEventRefused {
    #[error("`{0}` is not a webhook event: name one of {names}", names = WebhookEventType::names())]
    Unknown(String),
    #[error(
        "`{0}` is not sent yet, so a webhook that asked for it would hear nothing: name one of {names}",
        names = WebhookEventType::names()
    )]
    NeverSent(WebhookEventType),
}

impl fmt::Display for WebhookEventType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// When a failed delivery may be tried again: 1, 2, 4 … minutes, capped at an hour (as alert mails).
pub fn webhook_retry_after(tries: u32) -> core::time::Duration {
    let minutes = 1u64 << tries.saturating_sub(1).min(6);
    core::time::Duration::from_secs(minutes.min(LONGEST_WAIT_MINUTES) * 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_parses_as_itself() {
        for event in WebhookEventType::ALL {
            assert_eq!(WebhookEventType::parse(event.as_str()), Some(event));
        }
        assert_eq!(WebhookEventType::parse("deploy.other"), None);
    }

    #[test]
    fn an_event_nothing_raises_is_read_where_it_is_kept_and_refused_where_it_is_asked_for() {
        let backup = WebhookEventType::BackupCompleted;
        assert_eq!(WebhookEventType::parse("backup.completed"), Some(backup));
        let refused = WebhookEventType::offered("backup.completed").unwrap_err();
        assert_eq!(refused, WebhookEventRefused::NeverSent(backup));
        let said = refused.to_string();
        assert!(said.contains("not sent yet") && said.contains("server.hygiene_alert"), "{said}");
        for event in WebhookEventType::OFFERED {
            assert_eq!(WebhookEventType::offered(event.as_str()), Ok(event));
        }
        assert!(matches!(WebhookEventType::offered("deploy.other"), Err(WebhookEventRefused::Unknown(_))));
    }

    #[test]
    fn a_message_is_named_for_what_happened_and_to_what() {
        let ready = WebhookEventType::DeploySucceeded.message_id("rev_1a2b");
        assert_eq!(ready, "msg_deploy_succeeded_rev_1a2b");
        assert!(crate::msg_id_fits(&WebhookEventType::ServerHygieneAlert.message_id("srv_a-1.b")));
        assert_ne!(ready, WebhookEventType::DeployFailed.message_id("rev_1a2b"));
    }

    #[test]
    fn backoff_doubles_then_caps() {
        assert_eq!(webhook_retry_after(1), core::time::Duration::from_secs(60));
        assert_eq!(webhook_retry_after(2), core::time::Duration::from_secs(120));
        assert_eq!(webhook_retry_after(3), core::time::Duration::from_secs(240));
        assert_eq!(webhook_retry_after(10), core::time::Duration::from_secs(3600));
    }
}
