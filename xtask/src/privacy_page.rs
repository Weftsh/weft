//! Static gate: the periods weft.sh's privacy page promises are the ones the code keeps to (#559). A constant that
//! changes, or that is no longer where this looks, is refused until the page says the same. The page's 12 months and
//! 14 days are PostHog's settings and its 30 days to answer are a promise: no code holds those.

use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::security::without_tests;

const PAGE: &str = "web/site/src/content-privacy.ts";
/// Where the cookie `weft_ref` is written.
const REFERRAL: &str = "web/site/src/scripts/analytics.ts";
/// Where the source a visitor first came from is written, and for how many days.
const SOURCE: &str = "web/site/src/scripts/first-touch.ts";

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
