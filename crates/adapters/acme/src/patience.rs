//! How long the authority is waited for. The client under the adapter waits for an answer as long as the connection
//! stays up, and one that never comes would hold up every certificate on the server, those running out with it. So
//! nothing is asked of the authority but within a limit of its own here: past it the authority is unavailable, what was
//! put up to prove a name is taken back as after any failure, and the next name has its turn. The Rust rule pack's
//! `authority-asked-without-a-limit` holds that.

use std::time::Duration;

use instant_acme::RetryPolicy;
use weft_ports::CertError;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    /// The most one thing asked of the authority may take: a request, or the two or three it takes.
    pub(crate) answer: Duration,
    /// How long it has to check a challenge, and then to issue, asked again and again meanwhile.
    pub(crate) checks: Duration,
    /// The wait before it is asked the first time, each after that twice as long.
    pub(crate) first_look: Duration,
}

impl Patience {
    /// Let's Encrypt answers in a second or two; other authorities take most of a minute at their busiest.
    pub(crate) const USUAL: Self = Self {
        answer: Duration::from_secs(60),
        checks: Duration::from_secs(90),
        first_look: Duration::from_millis(500),
    };

    /// What `asking` the authority for `what` answers, waited for no longer than one answer may take.
    pub(crate) async fn answer<T>(self, what: &str, asking: impl Future<Output = T>) -> Result<T, CertError> {
        within(self.answer, what, asking).await
    }

    /// The same for what it is asked again and again until it is done: `asking` looks at the time only between two
    /// answers, so the last of them has its own limit on top.
    pub(crate) async fn checks<T>(self, what: &str, asking: impl Future<Output = T>) -> Result<T, CertError> {
        within(self.checks + self.answer, what, asking).await
    }

    /// How often it is asked meanwhile, and until when.
    pub(crate) fn polling(self) -> RetryPolicy {
        RetryPolicy::new().initial_delay(self.first_look).timeout(self.checks)
    }
}

async fn within<T>(limit: Duration, what: &str, asking: impl Future<Output = T>) -> Result<T, CertError> {
    tokio::time::timeout(limit, asking).await.map_err(|_ran_out| {
        CertError::Unavailable(format!("the authority did not answer within {} s: {what}", limit.as_secs()))
    })
}
