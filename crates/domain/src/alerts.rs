//! Alerts by email (decision 0100): the addresses a team names, each confirmed before it is mailed anything, the
//! mails themselves, and when an alert whose send failed is tried again or given up.

use core::fmt;
use std::time::Duration;

use crate::activity::Activity;
use crate::ids::TeamId;
use crate::session::SESSION_LENGTH;
use crate::time::Timestamp;

/// The most addresses a team may name.
pub const MOST_ALERT_ADDRESSES: usize = 10;
/// The most alert mails a team is sent in an hour; past it an alert is held, and stays in the log.
pub const ALERTS_PER_HOUR: usize = 30;
/// How long a confirmation link works.
pub const CONFIRM_WITHIN: Duration = Duration::from_secs(24 * 60 * 60);
/// How long after it was raised an alert whose sends keep failing is given up.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// How long a control plane holds an alert it claimed to send before another may claim it: longer than mailing
/// every address a team may name, each within the mailer's own time limit.
pub const ALERT_LEASE: Duration = Duration::from_secs(10 * 60);
/// The longest wait between two tries of an alert.
const LONGEST_WAIT_MINUTES: u64 = 60;
/// The longest an address may be (RFC 5321's limit on a path, less its brackets).
const LONGEST_ADDRESS: usize = 254;
/// The longest a subject may be before it is cut.
const LONGEST_SUBJECT: usize = 150;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not an email address: a name, one @ and a domain with a dot, with no spaces, quotes, brackets, commas \
     or semicolons"
)]
pub struct EmailAddressError(String);

/// An address alerts may be mailed to, lowercase: nothing in it can end a mail header or start another, or name a
/// second recipient.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EmailAddress(String);

impl EmailAddress {
    pub fn parse(text: &str) -> Result<Self, EmailAddressError> {
        let address = text.trim();
        let refused = || EmailAddressError(address.escape_debug().to_string());
        if address.len() > LONGEST_ADDRESS {
            return Err(refused());
        }
        let (name, domain) = address.split_once('@').ok_or_else(refused)?;
        if name_fits(name) && domain_fits(domain) {
            Ok(Self(address.to_ascii_lowercase()))
        } else {
            Err(refused())
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EmailAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The part before the `@`: printable ASCII with none of what quotes, comments, lists or routes are made of.
fn name_fits(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains("..")
        && name.chars().all(|c| c.is_ascii_graphic() && !"\"(),:;<>@[\\]".contains(c))
}

/// The domain: two labels or more, each letters, digits and inner hyphens (an internationalised domain in its
/// `xn--` form).
fn domain_fits(domain: &str) -> bool {
    let labels: Vec<&str> = domain.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            (1..=63).contains(&label.len())
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

/// An address a team named, and whether it has confirmed it wants the team's alerts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertAddress {
    pub address: EmailAddress,
    pub added_at: Timestamp,
    pub confirmed_at: Option<Timestamp>,
}

impl AlertAddress {
    pub fn confirmed(&self) -> bool {
        self.confirmed_at.is_some()
    }
}

/// Why no address of a team's may be mailed an encrypted export yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoExportAddress {
    /// It has confirmed none.
    NoneConfirmed,
    /// Each it has confirmed is too new: the one that may be mailed first, and how long until then.
    TooNew { first: EmailAddress, wait: Duration },
}

/// Where a team's encrypted export is mailed at `now` (decision 0200): the first of its addresses confirmed at least
/// [`SESSION_LENGTH`] ago. Whoever came by a browser's session can name an address of their own and confirm it, but the
/// session has ended by the time the address may be mailed the team's variables.
pub fn export_address(addresses: &[AlertAddress], now: Timestamp) -> Result<&EmailAddress, NoExportAddress> {
    let from = |named: &AlertAddress| named.confirmed_at.map(|at| at.plus(SESSION_LENGTH));
    if let Some(named) = addresses.iter().find(|named| from(named).is_some_and(|from| from <= now)) {
        return Ok(&named.address);
    }
    let next = addresses.iter().filter_map(|named| Some((from(named)?, &named.address)));
    match next.min_by_key(|(from, _)| *from) {
        Some((from, first)) => Err(NoExportAddress::TooNew { first: first.clone(), wait: from.since(now) }),
        None => Err(NoExportAddress::NoneConfirmed),
    }
}

/// One plain-text mail to one address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    pub to: EmailAddress,
    pub subject: String,
    pub text: String,
}

/// The mail that asks `to` whether it wants `team`'s alerts, with the link to the page that confirms it.
pub fn confirmation_mail(to: &EmailAddress, team: &TeamId, link: &str) -> Mail {
    let text = format!(
        "Someone on the Weft team {team} asked for its alerts to be mailed to {to}: a server gone offline or back, \
         production down or back up, a Weft release that broke apps, the servers limit near, and a takedown.\n\n\
         To get them, open this link within a day and press Confirm:\n{link}\n\n\
         If you did not expect this, ignore it: nothing more is sent to {to} unless it is confirmed.\n"
    );
    Mail { to: to.clone(), subject: "Confirm Weft alerts".to_owned(), text }
}

/// The mail that tells `to` what the team was told in its activity log: its subject what was done, up to the first
/// colon; its text what, why and when, where it shows on the dashboard at `dashboard`, and how to stop these mails.
pub fn alert_mail(entry: &Activity, to: &EmailAddress, dashboard: &str) -> Mail {
    let dashboard = dashboard.trim_end_matches('/');
    let team = &entry.team;
    let text = format!(
        "{what}\n\nWhy: {why}\nWhen: {when}\nTeam: {team}\n\n\
         It is in the team's activity log: {dashboard}/team/?tab=activity\n\n\
         {to} gets these because it confirmed Weft's alerts for {team}. To stop them, run \
         `weft alerts remove {to}`, or remove it on {dashboard}/team/?tab=alerts\n",
        what = entry.what,
        why = entry.why,
        when = entry.at.to_the_minute(),
    );
    Mail { to: to.clone(), subject: subject(&entry.what), text }
}

/// "Weft: " and what was done, up to its first colon, on one line and cut short when it is long.
fn subject(what: &str) -> String {
    let headline = what.split_once(": ").map_or(what, |(headline, _)| headline);
    let line: String = headline.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut cut: String = line.trim().chars().take(LONGEST_SUBJECT).collect();
    if line.trim().chars().count() > LONGEST_SUBJECT {
        cut.push('…');
    }
    format!("Weft: {cut}")
}

/// An alert in the outbox, as a control plane claimed it to send: the entry the team was told, how many times it
/// has been claimed (this claim included), and the addresses already mailed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub id: String,
    pub entry: Activity,
    pub tries: u32,
    pub sent_to: Vec<EmailAddress>,
}

/// How a claim of an alert ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertEnd {
    /// Every confirmed address was mailed (or none was confirmed).
    Sent,
    /// The team had been sent [`ALERTS_PER_HOUR`] mails in the hour.
    Held,
    /// A send failed: tried again at this time.
    Retry(Timestamp),
    /// Sends kept failing for [`GIVE_UP_AFTER`].
    GaveUp,
}

impl AlertEnd {
    /// After a send of an alert raised at `raised` failed on its `tries`th claim, at `now`: when it is tried again,
    /// or, a day after it was raised, never.
    pub fn after_failure(raised: Timestamp, tries: u32, now: Timestamp) -> Self {
        let next = now.plus(retry_in(tries));
        if next.since(raised) > GIVE_UP_AFTER { Self::GaveUp } else { Self::Retry(next) }
    }

    /// What the outbox keeps for it: `sent`, `held`, `waiting` or `gave up`.
    pub fn state(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Held => "held",
            Self::Retry(_) => "waiting",
            Self::GaveUp => "gave up",
        }
    }
}

/// How long after its `tries`th claim failed an alert waits: 1 minute, then 2, 4 and so on, an hour at most.
pub fn retry_in(tries: u32) -> Duration {
    let minutes = 1u64.checked_shl(tries.saturating_sub(1)).unwrap_or(u64::MAX).min(LONGEST_WAIT_MINUTES);
    Duration::from_secs(minutes * 60)
}

#[cfg(test)]
#[path = "alerts_tests.rs"]
mod tests;
