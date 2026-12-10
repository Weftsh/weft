//! `weft uptime` for people (decision 0055): whether production is up and since when, how much of the last day's
//! checks it answered, its outages of the last 30 days and its newest checks, times in UTC. `--json` gives the
//! view as the API answers it.

use weft_contracts::{CheckView, OutageView, UptimeView};

/// How many of the newest checks are shown.
const SHOWN: usize = 10;

/// `14:05`, of the day in UTC.
fn clock(at: u64) -> String {
    let of_day = at / 60_000 % 1_440;
    format!("{:02}:{:02}", of_day / 60, of_day % 60)
}

/// `less than a minute`, `1 minute`, `4 minutes`, `2 hours`, `3 days`: whole units, rounded down.
pub(crate) fn span(ms: u64) -> String {
    let minutes = ms / 60_000;
    let (n, unit) = match minutes {
        0 => return "less than a minute".to_owned(),
        1..120 => (minutes, "minute"),
        120..2_880 => (minutes / 60, "hour"),
        _ => (minutes / 1_440, "day"),
    };
    if n == 1 { format!("1 {unit}") } else { format!("{n} {unit}s") }
}

/// `99.9%`, `100%`.
fn share(answered: u64, checked: u64) -> String {
    let tenths = answered.saturating_mul(1_000) / checked.max(1);
    if tenths.is_multiple_of(10) {
        format!("{}%", tenths / 10)
    } else {
        format!("{}.{}%", tenths / 10, tenths % 10)
    }
}

fn outage(outage: &OutageView, now: u64) -> String {
    let started = format!("{} UTC, {} ago", clock(outage.started), span(now.saturating_sub(outage.started)));
    match outage.ended {
        Some(ended) => format!("  {started}: down {} ({})", span(ended - outage.started), outage.reason),
        None => format!("  {started}: still down ({})", outage.reason),
    }
}

fn check(check: &CheckView) -> String {
    let found = match (&check.status, &check.why) {
        (Some(status), _) => status.to_string(),
        (None, Some(why)) => why.clone(),
        (None, None) => "no answer".to_owned(),
    };
    let mark = if check.up { "up  " } else { "DOWN" };
    format!("  {}  {mark}  {found}, {} ms", clock(check.at), check.took_ms)
}

pub(crate) fn text(project: &str, view: &UptimeView, now: u64) -> String {
    if view.private {
        return format!(
            "{project} is private: it has no public address, so nothing checks it from outside. The projects in its \
             networks reach it at http://{project}.internal."
        );
    }
    let Some(url) = &view.url else {
        return format!(
            "{project} has no production yet, so nothing checks it: once a deploy of its production branch is \
             live, Weft checks it once a minute."
        );
    };
    let (Some(status), Some(since)) = (&view.status, view.since) else {
        return format!("{project}'s production has not been checked yet: Weft checks {url} once a minute.");
    };
    let mut lines = vec![
        format!(
            "{project}'s production is {status}, since {} UTC ({} ago).",
            clock(since),
            span(now.saturating_sub(since))
        ),
        format!(
            "It answered {} of {} checks in the last 24 hours ({}); Weft checks {url} once a minute, from outside.",
            view.answered,
            view.checked,
            share(view.answered, view.checked)
        ),
    ];
    if !view.outages.is_empty() {
        lines.push(String::new());
        lines.push("Outages in the last 30 days, newest first:".to_owned());
        lines.extend(view.outages.iter().rev().map(|o| outage(o, now)));
    }
    lines.push(String::new());
    lines.push("Newest checks (UTC):".to_owned());
    lines.extend(view.checks.iter().rev().take(SHOWN).map(check));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 14:00 UTC on some day.
    const TWO: u64 = 20_000 * 86_400_000 + 14 * 3_600_000;
    const MINUTE: u64 = 60_000;

    fn answered(at: u64, status: u16) -> CheckView {
        CheckView { at, up: status < 500, status: Some(status), why: None, took_ms: 42 }
    }

    fn view(status: &str, since: u64, checks: Vec<CheckView>, outages: Vec<OutageView>) -> UptimeView {
        let checked = checks.len() as u64;
        let answered = checks.iter().filter(|c| c.up).count() as u64;
        UptimeView {
            url: Some("https://shop.weft.sh/".to_owned()),
            private: false,
            status: Some(status.to_owned()),
            since: Some(since),
            answered,
            checked,
            checks,
            outages,
        }
    }

    #[test]
    fn says_whether_production_is_up_since_when_and_its_share_of_the_day() {
        let checks = vec![answered(TWO, 200), answered(TWO + MINUTE, 502), answered(TWO + 2 * MINUTE, 200)];
        let outage =
            OutageView { started: TWO + MINUTE, ended: Some(TWO + 2 * MINUTE), reason: "502".to_owned() };
        let text = text("shop", &view("up", TWO + 2 * MINUTE, checks, vec![outage]), TWO + 5 * MINUTE);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "shop's production is up, since 14:02 UTC (3 minutes ago).");
        assert_eq!(
            lines[1],
            "It answered 2 of 3 checks in the last 24 hours (66.6%); Weft checks https://shop.weft.sh/ once a \
             minute, from outside."
        );
        assert_eq!(lines[4], "  14:01 UTC, 4 minutes ago: down 1 minute (502)");
        assert_eq!(lines[7], "  14:02  up    200, 42 ms", "newest first: {text}");
        assert_eq!(lines[8], "  14:01  DOWN  502, 42 ms");
    }

    #[test]
    fn says_an_outage_that_has_not_ended_and_why_no_answer_came() {
        let failed =
            CheckView { at: TWO, up: false, status: None, why: Some("could not connect".into()), took_ms: 3 };
        let outage = OutageView { started: TWO, ended: None, reason: "could not connect".to_owned() };
        let text = text("shop", &view("down", TWO, vec![failed], vec![outage]), TWO + 2 * 3_600_000);
        assert!(text.starts_with("shop's production is down, since 14:00 UTC (2 hours ago)."), "{text}");
        assert!(text.contains("  14:00 UTC, 2 hours ago: still down (could not connect)"), "{text}");
        assert!(text.contains("  14:00  DOWN  could not connect, 3 ms"), "{text}");
    }

    #[test]
    fn says_less_than_a_minute_of_what_is_seconds_old() {
        let text = text("shop", &view("up", TWO, vec![answered(TWO, 200)], vec![]), TWO + 4_000);
        assert!(
            text.starts_with("shop's production is up, since 14:00 UTC (less than a minute ago)."),
            "{text}"
        );
    }

    #[test]
    fn says_why_nothing_was_checked() {
        let none = UptimeView {
            url: None,
            private: false,
            status: None,
            since: None,
            answered: 0,
            checked: 0,
            checks: vec![],
            outages: vec![],
        };
        assert!(text("blog", &none, TWO).starts_with("blog has no production yet, so nothing checks it"));
        let private = UptimeView { private: true, ..none.clone() };
        assert_eq!(
            text("blog", &private, TWO),
            "blog is private: it has no public address, so nothing checks it from outside. The projects in its \
             networks reach it at http://blog.internal."
        );
        let unchecked = UptimeView { url: Some("https://blog.weft.sh/".to_owned()), ..none };
        assert_eq!(
            text("blog", &unchecked, TWO),
            "blog's production has not been checked yet: Weft checks https://blog.weft.sh/ once a minute."
        );
    }

    #[test]
    fn rounds_the_share_down_so_a_failure_never_reads_as_100() {
        assert_eq!(share(1_439, 1_440), "99.9%");
        assert_eq!(share(3, 3), "100%");
        assert_eq!(share(0, 0), "0%");
    }
}
