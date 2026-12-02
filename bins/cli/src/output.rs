//! What the CLI prints: short text for people, the API's own JSON for programs.

use weft_contracts::{
    ApiError, DeploymentStatus, DeploymentView, EnvList, EnvValues, ImportReport, LogLineView, MemberList,
    ProjectView, ServerConnected, ServerInstalled, ServerView,
};

use crate::Done;

/// Signing in, tokens, and the team's members.
fn people(done: &Done) -> String {
    match done {
        Done::LoggedIn(login, path) => format!("Signed in as {login}. Your token is kept in {path}."),
        Done::LoggedOut(true) => "Signed out: the token for this control plane is forgotten.".to_owned(),
        Done::LoggedOut(false) => "There was no token for this control plane to forget.".to_owned(),
        Done::WhoAmI(who, now) => match (&who.agent, &who.login) {
            (Some(agent), _) => crate::tokens::agent(who, agent, *now),
            (None, Some(login)) => format!("{login} (a member of this team)"),
            (None, None) => "the operator's token (WEFT_TOKEN)".to_owned(),
        },
        Done::TokenCreated(created, now) => crate::tokens::created(created, *now),
        Done::Tokens(list, now) => crate::tokens::listed(list, *now),
        Done::TokenRevoked(revoked) => crate::tokens::revoked(revoked),
        Done::MemberAdded(added) if added.added => {
            format!("Added {}: they can sign in with GitHub, use the API and open previews.", added.login)
        }
        Done::MemberAdded(added) => format!("{} is a member already.", added.login),
        Done::Members(list) => members(list),
        Done::MemberRemoved(removed) if removed.removed => {
            format!("Removed {}: their tokens and sessions stop working now.", removed.login)
        }
        Done::MemberRemoved(removed) => format!("{} was not a member.", removed.login),
        _ => String::new(),
    }
}

/// Who may open a project, and cloud accounts.
fn access_and_clouds(done: &Done) -> String {
    match done {
        Done::Access(view) => crate::access::shown(view),
        Done::Shared(link) => crate::access::shared(link, crate::now_millis()),
        Done::CloudConnected(view) => crate::clouds::connected(view),
        Done::Clouds(views) => crate::clouds::listed(views),
        Done::CloudDisconnected(gone) => format!("Disconnected {}: its token is forgotten.", gone.provider),
        Done::CloudServerCreated(server) => crate::clouds::created(server),
        Done::CloudServerDestroyed(gone) => format!("Destroyed {} in {}.", gone.id, gone.provider),
        Done::CloudScaling(view) => crate::clouds::scaling(view),
        Done::Activity(entries) => crate::clouds::activity(entries, crate::now_millis()),
        _ => String::new(),
    }
}

/// A project's custom domains, and its bypass tokens.
fn domains_and_bypass(done: &Done) -> String {
    match done {
        Done::DomainAdded(project, d) => format!(
            "Added {} to {project}.\nPoint its DNS at the server running {project} (an A or AAAA record, or a CNAME \
             to its address); production answers on it from then on.\n  url   {}",
            d.domain, d.url
        ),
        Done::Domains(project, list) if list.domains.is_empty() => {
            format!("{project} has no custom domains. Add one with `weft domains add {project} <domain>`.")
        }
        Done::Domains(_, list) => {
            list.domains.iter().map(|d| d.domain.clone()).collect::<Vec<_>>().join("\n")
        }
        Done::DomainRemoved(project, r) if r.removed => format!("Removed {} from {project}.", r.domain),
        Done::DomainRemoved(project, r) => format!("{project} has no domain {}: nothing changed.", r.domain),
        Done::BypassCreated(project, created) => format!(
            "{}\nA bypass token for {project}'s {}, shown this once: keep it in your CI's secrets. It opens \
             them within seconds, once each server's router has it.\nSend it in the \
             x-weft-protection-bypass header; add x-weft-set-bypass-cookie: true to keep it in a browser.\n  id    {}",
            created.token, created.scope, created.id
        ),
        Done::BypassList(project, list) if list.tokens.is_empty() => {
            format!("{project} has no bypass tokens. Make one with `weft bypass create {project}`.")
        }
        Done::BypassList(_, list) => {
            list.tokens.iter().map(|t| format!("{}  {}", t.id, t.scope)).collect::<Vec<_>>().join("\n")
        }
        Done::BypassRevoked(project, r) if r.revoked => format!("Revoked {} on {project}.", r.id),
        Done::BypassRevoked(project, r) => {
            format!("{project} has no bypass token {}: nothing changed.", r.id)
        }
        _ => String::new(),
    }
}

pub(crate) fn text(done: &Done) -> String {
    match done {
        Done::Created(project) => format!("Created {}\n{}", project.name, details(project)),
        Done::Project(project) => format!("{}\n{}", project.name, details(project)),
        Done::Updated(project) => {
            format!("Updated {}: from its next deploy\n{}", project.name, details(project))
        }
        Done::Projects(projects) if projects.is_empty() => {
            "No projects yet. Create one with `weft projects create <name> --repo <owner/name>`.".to_owned()
        }
        Done::Projects(projects) => table(projects),
        Done::DeployPlan(project, plan) => crate::changes::deploy_plan(project, plan),
        Done::Linked(project, path) => format!(
            "Linked this folder to {project} ({path}): `weft deploy`, `weft dev`, `weft logs` and `weft env list` here use it."
        ),
        Done::Deploying(project, d) => format!(
            "Deploying {project} ({}) as {}: building.\nIt serves at its URL once a server has built it.\n  url   {}",
            d.branch, d.id, d.url
        ),
        Done::Deployments(list) if list.is_empty() => {
            "No deployments yet. Start one with `weft deploy <project>`.".to_owned()
        }
        Done::Deployments(list) => deployments(list),
        Done::Live(project, d) => format!("{project} now serves {} ({})\n  url   {}", d.id, d.branch, d.url),
        Done::Servers(list, _) if list.is_empty() => {
            "No servers yet. Start `weft-agent` on a server with this control plane's address and agent token.".to_owned()
        }
        Done::Servers(list, now) => servers(list, *now),
        Done::LoggedIn(..)
        | Done::LoggedOut(_)
        | Done::WhoAmI(..)
        | Done::TokenCreated(..)
        | Done::Tokens(..)
        | Done::TokenRevoked(_)
        | Done::MemberAdded(_)
        | Done::Members(_)
        | Done::MemberRemoved(_) => people(done),
        Done::Imported(report) => imported(report),
        Done::ServerConnected(server) => connected(server),
        // Only the script, so it can be piped into a shell on the server.
        Done::InstallScript(install) => install.script.trim_end().to_owned(),
        Done::Installed(installed) => installed_on(installed),
        Done::Access(_)
        | Done::Shared(_)
        | Done::CloudConnected(_)
        | Done::Clouds(_)
        | Done::CloudDisconnected(_)
        | Done::CloudServerCreated(_)
        | Done::CloudServerDestroyed(_)
        | Done::CloudScaling(_)
        | Done::Activity(_) => access_and_clouds(done),
        Done::EnvList(project, list) if list.variables.is_empty() => {
            format!("{project} has no variables yet. Set one with `weft env set {project} <NAME> <value>`.")
        }
        Done::EnvList(_, list) => env_table(list),
        Done::EnvChanged(project, changed) => crate::changes::env_changed(project, changed),
        Done::EnvValues(project, values) => dotenv(project, values),
        Done::Logs(project, view) if view.lines.is_empty() => {
            format!("Nothing in {project}'s logs yet: its processes have printed nothing a server has sent.")
        }
        Done::Logs(_, view) => view.lines.iter().map(log_line).collect::<Vec<_>>().join("\n"),
        Done::DomainAdded(..)
        | Done::Domains(..)
        | Done::DomainRemoved(..)
        | Done::BypassCreated(..)
        | Done::BypassList(..)
        | Done::BypassRevoked(..) => domains_and_bypass(done),
    }
}

/// `04:50:01  web     rev_abc  the line`: the time (UTC), the process and its revision, then the line.
pub(crate) fn log_line(line: &LogLineView) -> String {
    let seconds = (line.at / 1_000) % 86_400;
    let time = format!("{:02}:{:02}:{:02}", seconds / 3_600, seconds / 60 % 60, seconds % 60);
    format!("{time}  {:<7} {}  {}", line.process, line.revision, line.text)
}

pub(crate) fn json(done: &Done) -> String {
    let value = match done {
        Done::Created(project) | Done::Project(project) | Done::Updated(project) => {
            serde_json::to_string_pretty(project)
        }
        Done::Projects(projects) => serde_json::to_string_pretty(projects),
        Done::Deploying(_, d) | Done::Live(_, d) => serde_json::to_string_pretty(d),
        Done::DeployPlan(_, plan) => serde_json::to_string_pretty(plan),
        Done::Linked(project, path) => {
            serde_json::to_string_pretty(&serde_json::json!({ "project": project, "linked_in": path }))
        }
        Done::Deployments(list) => serde_json::to_string_pretty(list),
        Done::Servers(list, _) => serde_json::to_string_pretty(list),
        Done::LoggedIn(login, path) => {
            serde_json::to_string_pretty(&serde_json::json!({ "login": login, "kept_in": path }))
        }
        Done::LoggedOut(forgotten) => {
            serde_json::to_string_pretty(&serde_json::json!({ "forgotten": forgotten }))
        }
        Done::WhoAmI(who, _) => serde_json::to_string_pretty(who),
        Done::TokenCreated(created, _) => serde_json::to_string_pretty(created),
        Done::Tokens(list, _) => serde_json::to_string_pretty(list),
        Done::TokenRevoked(revoked) => serde_json::to_string_pretty(revoked),
        Done::MemberAdded(added) => serde_json::to_string_pretty(added),
        Done::Members(list) => serde_json::to_string_pretty(list),
        Done::Imported(report) => serde_json::to_string_pretty(report),
        Done::ServerConnected(server) => serde_json::to_string_pretty(server),
        Done::InstallScript(install) => serde_json::to_string_pretty(install),
        Done::Installed(installed) => serde_json::to_string_pretty(installed),
        Done::Access(view) => serde_json::to_string_pretty(view),
        Done::Shared(link) => serde_json::to_string_pretty(link),
        Done::CloudConnected(view) | Done::CloudScaling(view) => serde_json::to_string_pretty(view),
        Done::Clouds(views) => serde_json::to_string_pretty(views),
        Done::CloudDisconnected(gone) => serde_json::to_string_pretty(gone),
        Done::CloudServerCreated(server) => serde_json::to_string_pretty(server),
        Done::CloudServerDestroyed(gone) => serde_json::to_string_pretty(gone),
        Done::Activity(entries) => serde_json::to_string_pretty(entries),
        Done::MemberRemoved(removed) => serde_json::to_string_pretty(removed),
        Done::EnvList(_, list) => serde_json::to_string_pretty(list),
        Done::EnvChanged(_, changed) => serde_json::to_string_pretty(changed),
        Done::EnvValues(_, values) => serde_json::to_string_pretty(values),
        Done::Logs(_, view) => serde_json::to_string_pretty(view),
        Done::DomainAdded(_, d) => serde_json::to_string_pretty(d),
        Done::Domains(_, list) => serde_json::to_string_pretty(list),
        Done::DomainRemoved(_, r) => serde_json::to_string_pretty(r),
        Done::BypassCreated(_, created) => serde_json::to_string_pretty(created),
        Done::BypassList(_, list) => serde_json::to_string_pretty(list),
        Done::BypassRevoked(_, r) => serde_json::to_string_pretty(r),
    };
    value.unwrap_or_else(|error| format!("{{\"code\":\"internal\",\"message\":\"{error}\"}}"))
}

fn env_table(list: &EnvList) -> String {
    let width = list.variables.iter().map(|v| v.name.len()).max().unwrap_or(0).max(4);
    let mut lines = vec![format!("{:width$}  ENVIRONMENTS", "NAME")];
    lines.extend(list.variables.iter().map(|v| format!("{:width$}  {}", v.name, v.environments.join(", "))));
    lines.join("\n")
}

/// A .env file: `NAME=value`, quoted only when a value needs it, so most lines read as they were set.
fn dotenv(project: &str, values: &EnvValues) -> String {
    let mut lines = vec![format!("# weft env pull {project} --environment {}", values.environment)];
    lines.extend(values.values.iter().map(|(name, value)| format!("{name}={}", dotenv_value(value))));
    lines.join("\n")
}

fn dotenv_value(value: &str) -> String {
    let plain = value.chars().all(|c| c.is_ascii_alphanumeric() || "_-./:@%+,=?&".contains(c));
    if plain {
        return value.to_owned();
    }
    let mut quoted = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '$' => quoted.push_str("\\$"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

pub(crate) fn json_error(error: &ApiError) -> String {
    serde_json::to_string_pretty(error).unwrap_or_else(|_| error.message.clone())
}

fn details(project: &ProjectView) -> String {
    let root = project.root_directory.as_deref().unwrap_or("(the repository's root)");
    format!("  repo  {}\n  root  {root}\n  url   {}", project.repo, project.url)
}

fn connected(server: &ServerConnected) -> String {
    format!(
        "Connected {} ({}). Weft made it a key of its own; add the public half to the server:\n  {}\n\
         Then install Weft on it. Weft checks the server over SSH first, and installs nothing on one that \
         cannot run it:\n  {}",
        server.id, server.ssh, server.add_key, server.install
    )
}

fn installed_on(installed: &ServerInstalled) -> String {
    let mut lines = vec![format!(
        "Installed Weft on {} ({}, {}). Its agent dials out to the control plane, and the server shows as \
         online in `weft servers list` within seconds.",
        installed.id, installed.system, installed.arch
    )];
    lines.extend(installed.warnings.iter().map(|w| format!("Warning: {w}")));
    lines.extend(installed.log.lines().map(|line| format!("  | {line}")));
    lines.join("\n")
}

fn imported(report: &ImportReport) -> String {
    let name = &report.project.name;
    let how = if report.created { "a new project" } else { "the project it already had" };
    let list = |items: &[String]| if items.is_empty() { "none".to_owned() } else { items.join(", ") };
    let mut lines = vec![
        format!("Imported {name} from Vercel into {how}, {name}."),
        format!("  variables  {}", list(&report.variables)),
        format!("  domains    {}", list(&report.domains)),
        format!("  url        {}", report.project.url),
    ];
    if !report.not_carried_over.is_empty() {
        lines.push("Not carried over:".to_owned());
        lines.extend(report.not_carried_over.iter().map(|line| format!("  - {line}")));
    }
    lines.push(format!("Deploy it with `weft deploy {name}`."));
    lines.join("\n")
}

fn members(list: &MemberList) -> String {
    if list.members.is_empty() {
        return "No members yet. Add one by GitHub login with `weft members add <login>`.".to_owned();
    }
    list.members.iter().map(|m| m.login.clone()).collect::<Vec<_>>().join("\n")
}

fn table(projects: &[ProjectView]) -> String {
    let name_width = projects.iter().map(|p| p.name.len()).max().unwrap_or(0).max(4);
    let repo_width = projects.iter().map(|p| p.repo.len()).max().unwrap_or(0).max(4);
    let mut lines = vec![format!("{:<name_width$}  {:<repo_width$}  URL", "NAME", "REPO")];
    lines.extend(
        projects.iter().map(|p| format!("{:<name_width$}  {:<repo_width$}  {}", p.name, p.repo, p.url)),
    );
    lines.join("\n")
}

/// What a server's placed apps set aside, of the memory it has: `768/3936 MB`.
fn memory(server: &ServerView) -> String {
    match (server.reserved_mb, server.memory_mb) {
        (reserved, Some(total)) => format!("{reserved}/{total} MB"),
        (0, None) => String::new(),
        (reserved, None) => format!("{reserved} MB"),
    }
}

fn servers(list: &[ServerView], now: u64) -> String {
    let id_width = list.iter().map(|s| s.id.len()).max().unwrap_or(0).max(2);
    let version_width = list.iter().map(|s| s.agent_version.len()).max().unwrap_or(0).max(5);
    let status_width = list.iter().map(|s| s.status.len()).max().unwrap_or(0).max(6);
    // The memory column appears once some agent says how much it has, the host one once some server was
    // connected over SSH.
    let memory_width = list.iter().map(|s| memory(s).len()).max().unwrap_or(0);
    let memory_width = if memory_width > 0 { memory_width.max(6) } else { 0 };
    let hosts = list.iter().any(|s| s.host.is_some());
    let mut header =
        format!("{:<id_width$}  {:<version_width$}  {:<status_width$}  LAST SEEN", "ID", "AGENT", "STATUS");
    if memory_width > 0 {
        header = format!("{header}  {:<memory_width$}", "MEMORY");
    }
    let mut lines = vec![if hosts { format!("{header}  HOST") } else { header.trim_end().to_owned() }];
    lines.extend(list.iter().map(|s| {
        let ago = now.saturating_sub(s.last_seen) / 1000;
        let when = match ago {
            0..=59 => format!("{ago}s ago"),
            60..=3599 => format!("{}m ago", ago / 60),
            _ => format!("{}h ago", ago / 3600),
        };
        let host = s.host.as_deref().unwrap_or("");
        let memory = if memory_width > 0 { format!("{:<memory_width$}  ", memory(s)) } else { String::new() };
        let row = format!(
            "{:<id_width$}  {:<version_width$}  {:<status_width$}  {when:<9}  {memory}{host}",
            s.id, s.agent_version, s.status
        );
        let row = row.trim_end().to_owned();
        // A server takes prod, preview and build apps until it is labelled: only a narrower one says so.
        let takes =
            (!s.labels.is_empty() && s.labels.len() < 3).then(|| format!("takes {}", s.labels.join(", ")));
        let under: Vec<String> =
            [(!s.apps.is_empty()).then(|| s.apps.join(", ")), takes].into_iter().flatten().collect();
        if under.is_empty() { row } else { format!("{row}\n    {}", under.join("; ")) }
    }));
    lines.join("\n")
}

fn deployments(list: &[DeploymentView]) -> String {
    let id_width = list.iter().map(|d| d.id.len()).max().unwrap_or(0).max(2);
    let branch_width = list.iter().map(|d| d.branch.len()).max().unwrap_or(0).max(6);
    let mut lines = vec![format!("  {:<id_width$}  {:<branch_width$}  {:<8}  URL", "ID", "BRANCH", "STATUS")];
    lines.extend(list.iter().map(|d| {
        let status = match d.status {
            DeploymentStatus::Building => "building",
            DeploymentStatus::Ready => "ready",
            DeploymentStatus::Failed => "failed",
        };
        let live = if d.production { "*" } else { " " };
        let mut row =
            format!("{live} {:<id_width$}  {:<branch_width$}  {status:<8}  {}", d.id, d.branch, d.url);
        // The last line of a failed build's output is usually the error itself.
        if let Some(reason) = d.error.as_deref().and_then(|e| e.lines().rev().find(|l| !l.trim().is_empty()))
        {
            row.push_str(&format!("\n    {}", reason.trim()));
        }
        for warning in &d.warnings {
            row.push_str(&format!("\n    warning: {warning}"));
        }
        row
    }));
    if list.iter().any(|d| d.production) {
        lines.push("* production".to_owned());
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod tests;
