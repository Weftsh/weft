//! Alerts by email as the control plane runs them (decision 0100): the relay it was given, behind one object-safe
//! trait, and the loop that mails the outbox every half minute on every control plane that has one, each alert
//! claimed under a lease of its own, so control planes running side by side mail each address once
//! (`specs/tla/AlertOutbox.tla`).

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use weft_application::alerts::{Alerts, AlertsError, Delivered};
use weft_domain::Mail;
use weft_ports::{Clock, Mailer, MailerError, Tokens};

use crate::state::{AppState, Stores};

/// How often the outbox is looked at: an alert is mailed within half a minute of its entry.
pub const EVERY: Duration = Duration::from_secs(30);

/// The SMTP relay, or whatever the control plane was given in its place, behind one object-safe trait.
pub trait SendMail: Send + Sync {
    fn send_mail<'a>(
        &'a self,
        mail: &'a Mail,
    ) -> Pin<Box<dyn Future<Output = Result<(), MailerError>> + Send + 'a>>;
}

impl<T: Mailer> SendMail for T {
    fn send_mail<'a>(
        &'a self,
        mail: &'a Mail,
    ) -> Pin<Box<dyn Future<Output = Result<(), MailerError>> + Send + 'a>> {
        // The relay itself: whoever sends through it counts.
        // ast-grep-ignore: mail-sent-uncounted
        Box::pin(Mailer::send(self, mail))
    }
}

impl Mailer for dyn SendMail + '_ {
    async fn send(&self, mail: &Mail) -> Result<(), MailerError> {
        self.send_mail(mail).await
    }
}

/// The alerts use case over this control plane's stores and relay.
pub type AlertsOf<'a, S> = Alerts<'a, <S as Stores>::Activity, dyn SendMail, dyn Tokens, dyn Clock>;

impl<S: Stores> AppState<S> {
    pub fn alerts(&self) -> AlertsOf<'_, S> {
        Alerts {
            store: &*self.activity,
            mailer: self.mailer.as_deref(),
            tokens: &*self.tokens,
            clock: &*self.clock,
            public_url: &self.public_url,
        }
    }
}

/// One pass over the outbox: every alert due mailed to its team's confirmed addresses, as far as its lease allows.
pub async fn send<S: Stores>(state: &AppState<S>) -> Result<Delivered, AlertsError> {
    state.alerts().deliver().await
}

/// Mails the outbox every `EVERY` until the process stops, saying in its log what it did.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        match send(&state).await {
            Ok(delivered) => say(&delivered),
            Err(error) => tracing::error!(%error, "the alerts due were not mailed"),
        }
    }
}

/// Says what a pass did, louder when an alert was not mailed.
fn say(delivered: &Delivered) {
    let went = delivered.retrying.is_empty() && delivered.gave_up == 0;
    match said(delivered) {
        Some(did) if went => tracing::info!(%did, "went through the alerts due"),
        Some(did) => tracing::warn!(%did, "an alert due was not mailed"),
        None => {}
    }
}

/// A line for the control plane's log, when a pass did anything.
fn said(delivered: &Delivered) -> Option<String> {
    let Delivered { mails, sent, held, retrying, gave_up, let_go } = delivered;
    let mut parts = Vec::new();
    if *mails > 0 || *sent > 0 {
        parts.push(format!("{mails} mails sent, {sent} alerts mailed to every address"));
    }
    if *held > 0 {
        parts.push(format!("{held} held, the team having had its 30 alert mails this hour"));
    }
    parts.extend(retrying.iter().map(|why| format!("to be tried again: {why}")));
    if *gave_up > 0 {
        parts.push(format!("{gave_up} given up a day after they were raised"));
    }
    if *let_go > 0 {
        parts.push(format!("{let_go} let go of as their lease ran short"));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_nothing_of_a_pass_that_did_nothing() {
        assert_eq!(said(&Delivered::default()), None);
        let delivered = Delivered {
            mails: 2,
            sent: 1,
            retrying: vec!["srv_1 went offline: 451".to_owned()],
            ..Delivered::default()
        };
        assert_eq!(
            said(&delivered).as_deref(),
            Some(
                "2 mails sent, 1 alerts mailed to every address; to be tried again: srv_1 went offline: 451"
            )
        );
    }
}
