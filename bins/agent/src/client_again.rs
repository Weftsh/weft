//! A call the control plane held back, sent again (decision 0184). The control plane answers 429, with how many
//! seconds to wait, when this server's agent calls more often than its rate allows, and nothing the call asked for
//! has run. So the agent waits that long and sends it again, rather than losing a delivery's report (whose job would
//! then be delivered twice) or a build's claim to the limit.

use std::time::Duration;

use super::Client;

/// How long one call waits in all for the control plane to take it: past that it fails as any other refusal does.
pub(super) const MOST_WAITED: Duration = Duration::from_secs(60);

/// What sending a call comes to.
pub(super) type Answer = Result<ureq::http::Response<ureq::Body>, ureq::Error>;

impl Client {
    /// Sends with `send`, and sends again after each wait the control plane names in a 429, until it would have
    /// waited more than `MOST_WAITED` in all. `send` signs afresh each time, so a call sent again is signed for now.
    pub(super) fn sent(&self, send: impl Fn(&ureq::Agent) -> Answer) -> Answer {
        let mut waited = Duration::ZERO;
        loop {
            let answer = self.reach.call(&send);
            let wait = match &answer {
                Ok(held) if held.status() == ureq::http::StatusCode::TOO_MANY_REQUESTS => {
                    self.heard(held.headers());
                    retry_after(held.headers())
                }
                _ => None,
            };
            match wait {
                Some(wait) if waited + wait <= MOST_WAITED => {
                    std::thread::sleep(wait);
                    waited += wait;
                }
                _ => return answer,
            }
        }
    }
}

/// The whole seconds an answer's `Retry-After` says to wait, the only form the control plane sends.
fn retry_after(headers: &ureq::http::HeaderMap) -> Option<Duration> {
    let seconds = headers.get(ureq::http::header::RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()?;
    Some(Duration::from_secs(seconds))
}
