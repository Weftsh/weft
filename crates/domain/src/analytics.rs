//! Product analytics (PRD: "PostHog event for every new user action"; the funnel visit → CTA click → GitHub
//! sign-in → server connected → first live URL; decision 0028): what is sent, and nothing that names a
//! person. Events go by team, which is the funnel's unit.

use std::collections::BTreeMap;
use std::fmt;

use crate::github::GitHubLogin;
use crate::ids::{ProjectId, ServerId, TeamId};
use crate::time::Timestamp;

/// One event, as an analytics service takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    /// An operation's id (`projects.create`), or a funnel step (`signed_in`, `server_connected`, `live_url`).
    pub event: String,
    /// Whose it is: the team, never a person's name or login.
    pub distinct_id: String,
    pub properties: BTreeMap<String, Property>,
    /// What is sent as numbers, beside `properties`: how long an operation took.
    pub numbers: BTreeMap<String, u64>,
    pub at: Timestamp,
}

/// What one property of an event holds: a word written in Weft's own code, a number, a yes or no, or an id that names
/// nobody. All are sent as text.
///
/// An error's words, a file's name or a customer's domain do not go in: a `String` does not become one of these. Send a
/// fixed word or a number that stands for it, and keep the full text in the activity log or in the answer. Text that must
/// leave as somebody outside Weft wrote it goes through `Property::outside`, which names its kind.
///
/// A `TeamId` does not go in either, since a person's own team is named after their login: `AnalyticsId` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property(String);

impl Property {
    /// Text that somebody outside Weft wrote, or that may hold some: `kind` says which, and there why it may leave.
    pub fn outside(_kind: Outside, text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// A sum of money in whole `cents`, as `29.00`.
    pub fn money(cents: u64) -> Self {
        Self(format!("{}.{:02}", cents / 100, cents % 100))
    }

    /// The release of Weft itself that sent the event (a version and the commit it was built from, both
    /// Weft's own words, naming nobody): which build a thing happened under (issue 2573).
    pub fn release(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Every kind of text from outside that an event may carry. A new kind is a promise to whoever wrote the text: decision
/// 0028 and weft.sh/privacy must be true of it first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outside {
    /// What a person wrote in the dashboard's feedback form and the path of the page they were on, without its query. They
    /// sent it for us to read.
    Feedback,
    /// The `User-Agent` a tool on weft.sh was called with, cut to 512 characters: which browsers and agents use the tools.
    UserAgent,
    /// Where a visitor came from, as a sign-in link carried it (`ATTRIBUTION`), and PostHog's own id for them: which
    /// channel brings teams.
    Attribution,
    /// A person's referral code, which they share themselves: whose link brought a team.
    ReferralCode,
    /// An exception and its details: its type, message, stack and place, the request's id, method and route's pattern, and
    /// the page of the dashboard without its query. Without them nobody could find the fault.
    Exception,
    /// The settings of Vercel's a `vercel.json` names that Weft does not support, never a name or a value of the visitor's
    /// own: which to build next.
    VercelSettings,
    /// The number Stripe gave a credit, by which it is found there. It says nothing of who has it.
    StripePayment,
    /// The fields of an event logged with `telemetry::TARGET`, which `tracing` hands over as text: how Weft's own jobs end.
    /// The one such line, `finished` in `traced_jobs.rs`, sends fixed words, counts and the project's id (decision 0172);
    /// why a job failed stays in the team's log. The compiler does not hold a new field to that, only that line's test
    /// does, and nothing holds a new line: whoever adds one does.
    Telemetry,
}

/// What product analytics knows a team by (decision 0028). Made of a number alone, so no team's name and no login can be
/// put in its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AnalyticsId(u128);

impl AnalyticsId {
    /// The id with the 24 hexadecimal characters of `number`.
    pub const fn new(number: u128) -> Self {
        Self(number)
    }
}

impl fmt::Display for AnalyticsId {
    /// `anon_` and 24 hexadecimal characters: so short, it is not taken for a key by the rules that clean log lines.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "anon_{:024x}", self.0)
    }
}

/// As a test reads what was sent.
impl PartialEq<&str> for Property {
    fn eq(&self, text: &&str) -> bool {
        self.0 == *text
    }
}

impl From<&'static str> for Property {
    fn from(word: &'static str) -> Self {
        Self(word.to_owned())
    }
}

macro_rules! property_from {
    ($($kind:ty),*) => {
        $(impl From<$kind> for Property {
            fn from(value: $kind) -> Self {
                Self(value.to_string())
            }
        })*
    };
}
property_from!(bool, u16, u32, u64, usize, f64, AnalyticsId, &ProjectId, &ServerId);

/// Stops the build where a `Property` can be made of one of these: `made_of` is then found twice, and which one is meant
/// cannot be told.
macro_rules! never_from {
    ($($text:ty),*) => {
        $(const _: fn() = || {
            trait Made<Way> {
                fn made_of() {}
            }
            struct Twice;
            impl<T> Made<()> for T {}
            impl<T: From<$text>> Made<Twice> for T {}
            <Property as Made<_>>::made_of();
        };)*
    };
}
never_from!(String, &'static String, TeamId, &'static TeamId, GitHubLogin, &'static GitHubLogin);

/// The funnel steps the control plane sees, after the site's visit and CTA click.
pub mod funnel {
    pub const SIGNED_IN: &str = "signed_in";
    /// A new account's creation: a sign-in that lands a person on a first team they were not on before
    /// (issue 2573). `SIGNED_IN` fires on every sign-in; this one only on the first.
    pub const USER_SIGNED_UP: &str = "user_signed_up";
    pub const SERVER_CONNECTED: &str = "server_connected";
    pub const LIVE_URL: &str = "live_url";
}

/// Telemetry events (decision 0172): `tracing` events logged with this module's target, and sent to product
/// analytics where the control plane has them, under the team of the project they name.
pub mod telemetry {
    /// The target a telemetry event is logged with.
    pub const TARGET: &str = "weft::telemetry";
    /// A job in Weft's queue ended: its report was taken, or its last lease ran out.
    pub const JOB_FINISHED: &str = "job.finished";
}

/// The attribution a sign-in link carries from the site (its first-touch UTM parameters and referrer), and
/// the visitor's anonymous id there, kept through sign-up. Anything else on the link is dropped.
pub const ATTRIBUTION: [&str; 7] =
    ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content", "ref", "visitor"];

#[cfg(test)]
#[path = "analytics_tests.rs"]
mod tests;
