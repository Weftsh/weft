//! What `weft import vercel` prints (decision 0015): what moved, what did not, and the switch from Vercel to Weft,
//! step by step (decision 0098): deploy production first where it runs nowhere, then each domain's record, said
//! against where DNS points it now. Nothing is changed at the owner's DNS provider: they make each record.

use weft_contracts::{DomainView, ImportReport};
use weft_domain::{BuildSetting, DomainStatus};

pub(crate) fn imported(report: &ImportReport) -> String {
    let name = &report.project.name;
    let how = if report.created { "a new project" } else { "the project it already had" };
    let list = |items: &[String]| if items.is_empty() { "none".to_owned() } else { items.join(", ") };
    let mut lines = vec![
        format!("Imported {name} from Vercel into {how}, {name}."),
        format!("  variables  {}", list(&report.variables)),
        format!("  domains    {}", list(&report.domains)),
        format!("  url        {}", report.project.url),
    ];
    if !report.build.is_empty() {
        let carried: Vec<String> = BuildSetting::ALL
            .into_iter()
            .filter_map(|setting| Some(format!("{} `{}`", setting.words(), report.build.get(setting)?)))
            .collect();
        lines.push(format!("Carried the build settings made on Vercel's dashboard: {}.", carried.join(", ")));
    }
    if !report.not_carried_over.is_empty() {
        lines.push("Not carried over:".to_owned());
        lines.extend(report.not_carried_over.iter().map(|line| format!("  - {line}")));
    }
    lines.extend(switch(report));
    lines.join("\n")
}

/// The steps from Vercel to Weft; with no domain to switch, only the deploy that is still to make.
fn switch(report: &ImportReport) -> Vec<String> {
    let name = &report.project.name;
    let deploy = match (&report.project.production, report.variables.is_empty()) {
        (None, _) => {
            Some(format!("Deploy production first, so it answers once DNS points here: weft deploy {name}"))
        }
        (Some(_), false) => {
            Some(format!("Deploy again, so production has the variables imported: weft deploy {name}"))
        }
        (Some(_), true) => None,
    };
    if report.switch.is_empty() {
        return deploy.map(|_| format!("Deploy it with `weft deploy {name}`.")).into_iter().collect();
    }
    let steps = deploy.into_iter().chain(report.switch.iter().map(|domain| step(name, domain)));
    let mut lines = vec!["The switch from Vercel:".to_owned()];
    lines.extend(steps.enumerate().map(|(i, step)| format!("  {}. {step}", i + 1)));
    if report.switch.iter().any(|d| !matches!(d.status.as_deref(), Some("live" | "http"))) {
        lines.push(format!(
            "Weft takes each domain's certificate as soon as its record resolves. `weft domains list {name}` says \
             when each is live."
        ));
    }
    lines
}

/// One domain's step, by where DNS points it now (unchecked where the control plane checks no domains).
fn step(project: &str, domain: &DomainView) -> String {
    let d = &domain.domain;
    let status = domain
        .status
        .as_deref()
        .and_then(|word| DomainStatus::from_word(word, domain.status_detail.as_deref()));
    match status {
        Some(DomainStatus::Elsewhere { at }) => {
            format!("{d} points at {at}: make it {}.", record(project, domain))
        }
        Some(DomainStatus::Waiting) => format!("{d} has no record yet: make {}.", record(project, domain)),
        Some(DomainStatus::Certificate { why }) => {
            format!("{d} points here already; its certificate is not served yet ({why}).")
        }
        Some(DomainStatus::Live) => format!("{d} points here already, and is live."),
        Some(DomainStatus::Http) => format!("{d} points here already, and is live over HTTP."),
        Some(DomainStatus::Unchecked { why }) => {
            format!("{d}: DNS did not answer ({why}); make {}.", record(project, domain))
        }
        Some(DomainStatus::Cloudflare { .. }) => format!(
            "{d} resolves to Cloudflare, which Weft cannot see past: make {}, with Cloudflare's proxy off until it is \
             live.",
            record(project, domain)
        ),
        None => format!("{d}: make {}.", record(project, domain)),
    }
}

/// "CNAME www storefront.weft.sh at the DNS provider for storefront.com"; or, while production needs an address and
/// has none, when the record will be known.
fn record(project: &str, domain: &DomainView) -> String {
    let Some(zone) = domain.records.first().map(|r| r.zone.as_str()) else {
        return format!(
            "its record once {project} runs on a server (`weft domains list {project}` shows it then)"
        );
    };
    let records: Vec<String> =
        domain.records.iter().map(|r| format!("{} {} {}", r.kind, r.name, r.value)).collect();
    format!("{} at the DNS provider for {zone}", records.join(" and "))
}

#[cfg(test)]
#[path = "import_words_tests.rs"]
mod tests;
