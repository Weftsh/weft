//! Static gate: the periods weft.sh's privacy page promises are the ones the code keeps to (#559). A constant that
//! changes, or that is no longer where this looks, is refused until the page says the same. The page's 12 months and
//! 14 days are PostHog's settings and its 30 days to answer are a promise: no code holds those. What the page says a team
//! is sent to PostHog as is held to the functions that make it so, word for word (#1095).

use std::collections::BTreeSet;
use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::security::without_tests;

const PAGE: &str = "web/site/src/content-privacy.ts";
/// Where the cookie `weft_ref` is written.
const REFERRAL: &str = "web/site/src/scripts/analytics.ts";
/// Where the source a visitor first came from is written, and for how many days.
const SOURCE: &str = "web/site/src/scripts/first-touch.ts";

/// Where the id PostHog knows a team by is made.
const ANALYTICS_ID: &str = "bins/control-plane/src/analytics_id.rs";
/// Where a log line's team is put under that id, on its way to PostHog.
const LOG_LINES: &str = "bins/control-plane/src/posthog_logs.rs";

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

/// How long or how much one constant keeps, and how the page says it.
struct Kept {
    file: &'static str,
    constant: &'static str,
    /// The name of its row on the page.
    row: &'static str,
    /// The page's words for the constant's value, or nothing when they cannot say it whole.
    says: fn(u64) -> Option<String>,
}

const KEPT: [Kept; 5] = [
    Kept {
        file: "crates/domain/src/session.rs",
        constant: "SESSION_LENGTH",
        row: "Sign-in sessions",
        says: |seconds| whole(seconds, HOUR, "hours"),
    },
    Kept {
        file: "crates/ports/src/logs.rs",
        constant: "KEPT_LOG_LINES",
        row: "App logs",
        says: |lines| Some(format!("The newest {} lines of each project", thousands(lines))),
    },
    Kept {
        file: "crates/ports/src/logs.rs",
        constant: "KEPT_BUILDS",
        row: "Build output",
        says: |builds| Some(format!("The newest {} builds of each project", thousands(builds))),
    },
    Kept {
        file: "crates/ports/src/metrics.rs",
        constant: "KEPT_METRIC_MINUTES",
        row: "Performance numbers",
        says: |minutes| whole(minutes, 60, "hours"),
    },
    Kept {
        file: "crates/domain/src/uptime.rs",
        constant: "KEPT_OUTAGES",
        row: "Outage history",
        says: |seconds| whole(seconds, DAY, "days"),
    },
];

/// What the page says of what is sent, and the function that makes it true, as it was when the page was last read
/// against it. Any other body may send something else, and no check can tell: somebody reads the page again.
struct Sent {
    file: &'static str,
    name: &'static str,
    body: &'static str,
    says: &'static str,
}

const NOT_WHO: &str = "under an ID that does not say who the team is.";

const SENT: [Sent; 3] = [
    Sent {
        file: ANALYTICS_ID,
        name: "id_of",
        body: r#"
            let digest = sha256_hex(format!("{}{team}", self.0).as_bytes());
            let first = digest.get(..24).and_then(|first| u128::from_str_radix(first, 16).ok());
            AnalyticsId::new(first.unwrap_or_default())
        "#,
        says: NOT_WHO,
    },
    Sent {
        file: ANALYTICS_ID,
        name: "analytics_id",
        body: "self.database.analytics_key.id_of(team)",
        says: NOT_WHO,
    },
    Sent {
        file: LOG_LINES,
        name: "leaving",
        body: r#"
            for (name, value) in &mut line.fields {
                if name == "team"
                    && let (Some(key), FieldValue::Text(team)) = (&self.teams, value)
                    && let Ok(own) = TeamId::parse(team)
                {
                    *team = key.id_of(&own).to_string();
                }
            }
            line.leaving()
        "#,
        says: "They name your team by that same ID",
    },
];

pub(crate) fn shape(root: &Path) -> Vec<String> {
    problems(|file| std::fs::read_to_string(root.join(file)).ok())
}

fn problems(read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let Some(page) = read(PAGE).map(|text| strip_comments_preserving_newlines(&text)) else {
        return vec![format!("{PAGE} cannot be read: it holds what the privacy page says is kept")];
    };
    let mut problems = Vec::new();
    for Kept { file, constant, row, says } in KEPT {
        let Some(said) = read(file).and_then(|text| value(&text, constant)).and_then(says) else {
            problems.push(unread(file, constant));
            continue;
        };
        if !page.contains(&format!(r#"name: "{row}", period: "{said}""#)) {
            problems.push(format!(
                "{PAGE}: `{constant}` ({file}) keeps \"{said}\", and the row \"{row}\" does not say so: a change to \
                 what is kept changes the privacy page and its date"
            ));
        }
    }
    match read(REFERRAL).and_then(|text| cookie_age(&text)).and_then(|age| whole(age, DAY, "days")) {
        None => problems.push(unread(REFERRAL, "max-age of weft_ref")),
        Some(days) if !page.contains(&format!("a cookie remembers their code for {days}.")) => {
            problems.push(format!(
                "{PAGE}: the cookie `weft_ref` ({REFERRAL}) is kept {days}, and the page does not say \"a cookie \
                 remembers their code for {days}.\""
            ));
        }
        Some(_) => {}
    }
    match read(SOURCE).and_then(|text| value(&text, "KEPT_DAYS")) {
        None => problems.push(unread(SOURCE, "KEPT_DAYS")),
        Some(days) if !page.contains(&format!("We remember where you first came from for {days} days.")) => {
            problems.push(format!(
                "{PAGE}: a visitor's source ({SOURCE}) is kept `KEPT_DAYS`, and the page does not say \"We remember \
                 where you first came from for {days} days.\""
            ));
        }
        Some(_) => {}
    }
    for Sent { file, name, body, says } in SENT {
        match read(file).and_then(|text| function(&text, name)) {
            None => problems.push(format!(
                "{file}: cannot read `fn {name}`, which the privacy page describes: teach \
                 xtask/src/privacy_page.rs where it is now"
            )),
            Some(now) if now != unspaced(body) => problems.push(format!(
                "{file}: `fn {name}` changed, and {PAGE} says \"{says}\" of what it does: read the page against it, \
                 change the page and its date if that is no longer true, then put the new body in \
                 xtask/src/privacy_page.rs"
            )),
            Some(_) => {}
        }
    }
    for says in SENT.iter().map(|sent| sent.says).collect::<BTreeSet<_>>() {
        if !page.contains(says) {
            problems.push(format!(
                "{PAGE}: the page does not say \"{says}\", which is what the code sends to PostHog of a team"
            ));
        }
    }
    problems
}

fn unread(file: &str, what: &str) -> String {
    format!(
        "{file}: cannot read `{what}` as a number the privacy page can say: write it as a product of numbers, or \
         teach xtask/src/privacy_page.rs where it is now"
    )
}

/// What the constant `name` is in the Rust `text` that ships: a product of numbers, or `Duration::from_secs` of one.
fn value(text: &str, name: &str) -> Option<u64> {
    let code = without_tests(&blank_literals(&strip_comments_preserving_newlines(text)));
    let (_, after) = code.split_once(&format!("const {name}:"))?;
    let given = after.split(';').next()?.split_once('=')?.1.trim();
    let given = given
        .strip_prefix("Duration::from_secs(")
        .and_then(|seconds| seconds.strip_suffix(')'))
        .unwrap_or(given);
    product(given)
}

/// The body of the one function `name` in the Rust `text` that ships, with no comments and no spaces. It ends at the brace
/// that rustfmt puts under the first letter of its line.
fn function(text: &str, name: &str) -> Option<String> {
    let code = without_tests(&strip_comments_preserving_newlines(text));
    let head = format!("fn {name}(");
    let mut lines = code.lines().skip_while(|line| !line.contains(&head));
    let first = lines.next()?;
    let end = format!("{}}}", first.get(..first.len() - first.trim_start().len())?);
    let mut body = String::new();
    // The head may be broken over lines, up to the one that opens the body.
    if !first.ends_with('{') {
        lines.by_ref().find(|line| line.ends_with('{'))?;
    }
    loop {
        match lines.next()? {
            line if line == end => break,
            line => body.push_str(line),
        }
    }
    // With two of the name, nothing says which of them the page is about.
    lines.all(|line| !line.contains(&head)).then(|| unspaced(&body))
}

fn unspaced(code: &str) -> String {
    code.split_whitespace().collect()
}

/// How many seconds the site's script keeps its cookie. With two in it, nothing says which of them is `weft_ref`'s.
fn cookie_age(text: &str) -> Option<u64> {
    let code = strip_comments_preserving_newlines(text);
    let mut ages = code.split("max-age=").skip(1);
    let age = ages.next()?;
    if ages.next().is_some() {
        return None;
    }
    product(age.strip_prefix("${")?.split('}').next()?)
}

fn product(text: &str) -> Option<u64> {
    text.split('*')
        .try_fold(1_u64, |all, number| all.checked_mul(number.trim().replace('_', "").parse().ok()?))
}

/// `amount` in whole `unit`s of `size`, if it is some.
fn whole(amount: u64, size: u64, unit: &str) -> Option<String> {
    (amount > size && amount.is_multiple_of(size)).then(|| format!("{} {unit}", amount / size))
}

/// `number` as the page writes it: 5,000.
fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut said = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

#[cfg(test)]
#[path = "privacy_page_tests.rs"]
mod tests;
