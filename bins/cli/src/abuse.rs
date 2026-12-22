//! `weft abuse` (decision 0089): the reports of abuse waiting to be read and the projects taken down, and taking a
//! project down, putting it back, and dismissing a report. The operator's alone: the control plane refuses any other
//! token.

use clap::{Args, Subcommand};
use weft_contracts::{AbuseView, ApiError, ReportDismissed, ReportView, Restored, TakeDown, TakedownView};

use crate::Done;
use crate::agents::ago;
use crate::client::{Client, segment};

/// `weft abuse`: shows what was reported and what is taken down, or acts on one.
#[derive(Debug, Args)]
pub struct AbuseArgs {
    #[command(subcommand)]
    pub command: Option<AbuseCommand>,
}

#[derive(Debug, Subcommand)]
pub enum AbuseCommand {
    /// Take a project down: its names leave DNS and its servers stop serving and running it within a minute,
    /// deploys are refused, its open reports close, and its team is shown why
    Takedown {
        /// The project: its address, its team and name (`team_acme/shop`), its id, or its name while one team alone has it
        project: String,
        /// Why, in words its team is shown: "Phishing for a bank's customers"
        #[arg(long)]
        reason: String,
    },
    /// Put a project taken down back: its names and routes return, and the reputation check leaves it alone from then
    Restore {
        /// The project: its address, its team and name (`team_acme/shop`), its id, or its name while one team alone has it
        project: String,
    },
    /// Close a report with nothing done: the app was not what it said
    Dismiss {
        /// The report's id, from `weft abuse`
        report: String,
    },
}

/// What `weft abuse` did. `Shown` carries the time it was asked, in seconds since the epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AbuseDone {
    Shown(AbuseView, u64),
    TakenDown(TakedownView),
    Restored(Restored),
    Dismissed(ReportDismissed),
}

pub(crate) fn execute(client: &Client, command: Option<AbuseCommand>) -> Result<Done, ApiError> {
    let takedown = |project: &str| format!("/v1/abuse/takedowns/{}", segment(project));
    let done = match command {
        None => AbuseDone::Shown(client.get("/v1/abuse")?, crate::now_millis() / 1000),
        Some(AbuseCommand::Takedown { project, reason }) => {
            AbuseDone::TakenDown(client.post(&takedown(&project), &TakeDown { reason })?)
        }
        Some(AbuseCommand::Restore { project }) => AbuseDone::Restored(client.delete(&takedown(&project))?),
        Some(AbuseCommand::Dismiss { report }) => {
            let path = format!("/v1/abuse/reports/{}/dismiss", segment(&report));
            AbuseDone::Dismissed(client.post(&path, &serde_json::json!({}))?)
        }
    };
    Ok(Done::Abuse(done))
}

pub(crate) fn json(done: &AbuseDone) -> serde_json::Result<String> {
    match done {
        AbuseDone::Shown(view, _) => serde_json::to_string_pretty(view),
        AbuseDone::TakenDown(view) => serde_json::to_string_pretty(view),
        AbuseDone::Restored(restored) => serde_json::to_string_pretty(restored),
        AbuseDone::Dismissed(dismissed) => serde_json::to_string_pretty(dismissed),
    }
}

pub(crate) fn text(done: &AbuseDone) -> String {
    match done {
        AbuseDone::Shown(view, now) => shown(view, *now),
        AbuseDone::TakenDown(view) => format!(
            "Took {} down: its names leave DNS and its servers stop serving it within a minute, and deploys are \
             refused. Its team is shown: {}.\nPut it back with `weft abuse restore {}/{}`.",
            view.project, view.said, view.team, view.project
        ),
        AbuseDone::Restored(restored) => format!(
            "Put {} back: its names and routes return within a minute, and the reputation check leaves it alone \
             from now.",
            restored.project
        ),
        AbuseDone::Dismissed(dismissed) => format!("Dismissed report {}: nothing was done.", dismissed.id),
    }
}

fn shown(view: &AbuseView, now: u64) -> String {
    if view.reports.is_empty() && view.taken_down.is_empty() {
        return "No report is waiting, and no project is taken down.".to_owned();
    }
    let mut lines = Vec::new();
    match view.reports.len() {
        0 => lines.push("No report is waiting.".to_owned()),
        1 => lines.push("1 report waiting:".to_owned()),
        n => lines.push(format!("{n} reports waiting:")),
    }
    for report in &view.reports {
        lines.extend(reported(report, now));
    }
    if !view.taken_down.is_empty() {
        lines.push(String::new());
        lines.push("Taken down:".to_owned());
        for down in &view.taken_down {
            let when = ago(now.saturating_sub(down.at / 1000));
            lines.push(format!("  {} ({}), {when}: {}", down.project, down.team, down.said));
        }
        lines.push("Put one back with `weft abuse restore <team>/<project>`.".to_owned());
    }
    if !view.reports.is_empty() {
        lines.push(String::new());
        lines.push(
            "Take a project down with `weft abuse takedown <address> --reason <why>`, or dismiss a report with \
             `weft abuse dismiss <id>`."
                .to_owned(),
        );
    }
    lines.join("\n")
}

/// One report: its id, project, reason and how often, then the address, what was said and where to answer.
fn reported(report: &ReportView, now: u64) -> Vec<String> {
    let times = match report.times {
        1 => "reported once".to_owned(),
        n => format!("reported {n} times"),
    };
    let last = ago(now.saturating_sub(report.last_at / 1000));
    let since = if report.deleted { ", deleted since" } else { "" };
    let mut lines = vec![
        format!(
            "  {}  {} ({}{since})  {}  {times}, last {last}",
            report.id, report.project, report.team, report.reason
        ),
        format!("      {}", report.url),
    ];
    lines.extend(words(&report.details, report.contact.as_deref()));
    for said in &report.latest {
        lines.push(format!("      {}, {}", said.url, ago(now.saturating_sub(said.at / 1000))));
        lines.extend(words(&said.details, said.contact.as_deref()));
    }
    lines
}

/// What a reporter wrote, and where to answer them.
fn words(details: &str, contact: Option<&str>) -> Vec<String> {
    let said = (!details.is_empty()).then(|| format!("      \"{details}\""));
    said.into_iter().chain(contact.map(|contact| format!("      answer at {contact}"))).collect()
}

#[cfg(test)]
mod tests {
    use weft_contracts::SaidView;

    use super::*;

    fn report(times: u32) -> ReportView {
        ReportView {
            id: "abr_1".to_owned(),
            url: "https://shop.weft.test/login".to_owned(),
            project: "shop".to_owned(),
            team: "team_a".to_owned(),
            reason: "phishing".to_owned(),
            details: "A copy of my bank's sign-in page".to_owned(),
            contact: None,
            times,
            first_at: 1_000_000,
            last_at: 1_060_000,
            latest: Vec::new(),
            deleted: false,
        }
    }

    #[test]
    fn shows_what_the_latest_reports_said_under_the_first() {
        let said = SaidView {
            url: "https://shop.weft.test/pay".to_owned(),
            details: "It asked for my card".to_owned(),
            contact: Some("seen@example.com".to_owned()),
            at: 1_060_000,
        };
        let view = AbuseView {
            reports: vec![ReportView { latest: vec![said], ..report(2) }],
            taken_down: Vec::new(),
        };
        let text = text(&AbuseDone::Shown(view, 1_120));
        assert!(
            text.contains(
                "sign-in page\"\n      https://shop.weft.test/pay, 1m ago\n      \"It asked for my card\"\n      \
                 answer at seen@example.com"
            ),
            "{text}"
        );
    }

    #[test]
    fn shows_each_report_with_how_often_and_each_takedown_with_why() {
        let down = TakedownView {
            project: "blog".to_owned(),
            team: "team_b".to_owned(),
            by: "check".to_owned(),
            reason: "Google's Web Risk lists https://blog.weft.test/ for phishing".to_owned(),
            at: 1_000_000,
            said: "taken down by this control plane's reputation check: Google's Web Risk lists \
                   https://blog.weft.test/ for phishing"
                .to_owned(),
        };
        let view = AbuseView { reports: vec![report(1), report(3)], taken_down: vec![down] };
        let text = text(&AbuseDone::Shown(view, 1_120));
        assert!(text.starts_with("2 reports waiting:"), "{text}");
        assert!(text.contains("abr_1  shop (team_a)  phishing  reported once, last 1m ago"), "{text}");
        assert!(text.contains("reported 3 times"), "{text}");
        assert!(
            text.contains("      https://shop.weft.test/login\n      \"A copy of my bank's sign-in page\"")
        );
        assert!(
            text.contains("  blog (team_b), 2m ago: taken down by this control plane's reputation check")
        );
        let empty = AbuseDone::Shown(AbuseView::default(), 0);
        assert_eq!(super::text(&empty), "No report is waiting, and no project is taken down.");
    }
}
