//! What `weft import vercel` prints (decision 0015): what moved, what did not, and the switch from Vercel to Weft,
//! step by step (decision 0098): deploy production first where it runs nowhere, then each domain's record, said
//! against where DNS points it now. Nothing is changed at the owner's DNS provider: they make each record.

use std::io::BufRead;

use weft_contracts::{ApiError, DomainView, ImportReport, ImportVercel};
use weft_domain::{BuildSetting, DomainStatus};

use crate::args::ImportCommand;
use crate::client::Client;
use crate::deploy_words::{Production, first_deploy};
use crate::{Done, secret};

/// `weft import vercel`: the Vercel token from `VERCEL_TOKEN`, or read from the input, never from the command line,
/// where shell history would keep it. `json` prints the API's answer alone, so nothing more is asked for its words.
pub(crate) fn execute(
    client: &Client,
    command: ImportCommand,
    env: &impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
    json: bool,
) -> Result<Done, ApiError> {
    let ImportCommand::Vercel { vercel_project, team, name } = command;
    let vercel_token = secret::read(env, "VERCEL_TOKEN", input, "Vercel token")?;
    let request = ImportVercel { vercel_project, vercel_token, vercel_team: team, name };
    let report: ImportReport = client.post("/v1/import/vercel", &request)?;
    // The report's own `production` is absent too where the control plane could not read it.
    let production = match json {
        true => Production::Unread,
        false => Production::read(client, &report.project.name, &report.project.production_branch),
    };
    Ok(Done::Imported(Box::new(report), production))
}

pub(crate) fn imported(report: &ImportReport, production: &Production) -> String {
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
    lines.extend(switch(report, production));
    lines.join("\n")
}

/// The steps from Vercel to Weft; with no domain to switch, only the deploy that is still to make.
fn switch(report: &ImportReport, production: &Production) -> Vec<String> {
    let name = &report.project.name;
    let deploy = match (production, report.variables.is_empty()) {
        (Production::Nothing, _) if report.switch.is_empty() => {
            Some(format!("Deploy it with `{}`.", first_deploy(name)))
        }
        (Production::Nothing, _) => Some(format!(
            "Deploy production first, so it answers once DNS points here: {}",
            first_deploy(name)
        )),
        (Production::Serves(again), false) => {
            Some(format!("Deploy again, so production has the variables imported: {again}"))
        }
        (Production::Serves(_), true) => None,
        (Production::Unread, false) => {
            Some("Deploy production again, so it has the variables imported.".to_owned())
        }
        (Production::Unread, true) => Some("If production serves nothing yet, deploy it first.".to_owned()),
    };
    if report.switch.is_empty() {
        return deploy.into_iter().collect();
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
