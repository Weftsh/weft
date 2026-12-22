//! What the CLI prints: short text for people, the API's own JSON for programs.

use weft_contracts::{
    ApiError, LogLineView, MemberAdded, MemberList, MemberView, ServerConnected, ServerInstalled,
};

use crate::Done;
use crate::tables::{deployments, servers, table};

/// Signing in, tokens, and the team's members.
fn people(done: &Done) -> String {
    match done {
        Done::LoggedIn(signed) => crate::login::signed_in(signed),
        Done::LoggedOut(true) => "Signed out: the token for this control plane is forgotten.".to_owned(),
        Done::LoggedOut(false) => "There was no token for this control plane to forget.".to_owned(),
        Done::WhoAmI(who, now) => match (&who.agent, &who.login) {
            (Some(agent), _) => crate::tokens::agent(who, agent, *now),
            // Which team, where the control plane says: someone may be on several, and acts for the first they joined.
            (None, Some(login)) => match &who.team {
                Some(team) => format!("{login} (a member of the team {team})"),
                None => format!("{login} (a member of this team)"),
            },
            (None, None) => "the operator's token (WEFT_TOKEN)".to_owned(),
        },
        Done::TokenCreated(created, now) => crate::tokens::created(created, *now),
        Done::Tokens(list, now) => crate::tokens::listed(list, *now),
        Done::TokenRevoked(revoked) => crate::tokens::revoked(revoked),
        Done::MemberAdded(MemberAdded { login, added, join_at: Some(at) }) => {
            let asked = if *added { "is asked" } else { "has been asked, and has not said yes yet," };
            format!("{login} {asked} onto your team: they are on it once they say yes at {at}")
        }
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
        Done::Firewall(view, said) => crate::firewall::shown(view, said.as_deref()),
        Done::Networks(done) => crate::networks::text(done),
        Done::Marketplace(done) => crate::marketplace::text(done),
        Done::Webhooks(done) => crate::webhooks::text(done),
        Done::Alerts(done) => crate::alerts::text(done),
        Done::Jobs(done, now) => crate::jobs::text(done, *now),
        Done::Blobs(done, now) => crate::blobs::text(done, *now),
        Done::Shared(project, link) => crate::access::shared(project, link, crate::now_millis()),
        Done::CloudConnected(view) => crate::clouds::connected(view),
        Done::Clouds(views) => crate::clouds::listed(views),
        Done::CloudSizes(view) => crate::clouds::sizes(view),
        Done::CloudDisconnected(gone) => format!("Disconnected {}: its token is forgotten.", gone.provider),
        Done::CloudServerCreated(server) => crate::clouds::created(server),
        Done::CloudServerDestroyed(gone) => crate::clouds::destroyed(gone),
        Done::ServerRemoved(gone) => crate::clouds::removed(gone),
        Done::ServerDrained(drained) => crate::servers::drained(drained),
        Done::ServerUndrained(undrained) => crate::servers::undrained(undrained),
        Done::SshKey(done) => crate::servers::text(done),
        Done::CloudChanged(view, changed) => crate::clouds::changed(view, *changed),
        Done::Activity(entries) => crate::clouds::activity(entries, crate::now_millis()),
        Done::GitHubRepos(listed) => github_repos(listed),
        _ => String::new(),
    }
}

/// What Weft's GitHub App reads for the team: each repository, the private ones marked, then where to add more.
fn github_repos(listed: &weft_contracts::GitHubRepositories) -> String {
    if listed.repositories.is_empty() {
        return format!(
            "Weft's GitHub App reads none of the team's repositories yet: install it, on the repositories you choose, \
             at\n  {}",
            listed.install_url
        );
    }
    let width = listed.repositories.iter().map(|r| r.repo.len()).max().unwrap_or(0);
    let lines: Vec<String> = listed
        .repositories
        .iter()
        .map(|r| format!("{:<width$}  {}", r.repo, if r.private { "private" } else { "public" }))
        .collect();
    format!("{}\n\nInstall it on more at {}", lines.join("\n"), listed.install_url)
}

/// A project's custom domains, and its bypass tokens.
fn domains_and_bypass(done: &Done) -> String {
    match done {
        Done::DomainAdded(project, d) => crate::domain_words::added(project, d),
        Done::Domains(project, list) => crate::domain_words::list(project, list),
        Done::DomainRemoved(project, r) if r.removed => format!("Removed {} from {project}.", r.domain),
        Done::DomainRemoved(project, r) => format!("{project} has no domain {}: nothing changed.", r.domain),
        Done::BypassCreated(project, created) => format!(
            "{}\nA bypass token for {project}'s {}, shown this once: keep it in your CI's secrets. It opens \
             them within seconds, once each server's router has it.\nSend it in the \
             x-weft-protection-bypass header, to them alone. For a browser, send it once with \
             x-weft-set-bypass-cookie: true and open pages with the cookie that comes back.\n  id    {}",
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
        Done::Created(_) | Done::Project(_) | Done::ProjectDeleted(_) => projects_said(done),
        Done::Updated(project, changed) => crate::changes::updated(project, changed, &crate::project_words::details(project)),
        Done::Projects(projects) if projects.is_empty() => {
            "No projects yet. Create one with `weft projects create <name> --repo <owner/name>`.".to_owned()
        }
        Done::Projects(projects) => table(projects),
        Done::DeployPlan(project, plan) => crate::changes::deploy_plan(project, plan),
        Done::Linked(project, path) => format!(
            "Linked this folder to {project} ({path}): `weft deploy`, `weft dev`, `weft logs` and `weft env list` here use it."
        ),
        Done::Deploying(project, d) => crate::deploy::deploying(project, d),
        Done::Folder(done) => crate::deploy::text(done, crate::now_millis()),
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
        Done::Imported(report) => crate::import_words::imported(report),
        Done::ServerConnected(server) => connected(server),
        Done::InstallScript(install) => install.script.trim_end().to_owned(),
        Done::Installed(installed) => installed_on(installed),
        Done::Edge(_)
        | Done::Abuse(_)
        | Done::Billing(_)
        | Done::Referrals(_)
        | Done::ShareLinks(_)
        | Done::AppKey(_)
        | Done::Diagnosis(_) => platform(done),
        Done::Access(_)
        | Done::Firewall(..)
        | Done::Networks(_)
        | Done::Marketplace(_)
        | Done::Webhooks(_)
        | Done::Alerts(_)
        | Done::Jobs(..)
        | Done::Blobs(..)
        | Done::Shared(..)
        | Done::CloudConnected(_)
        | Done::Clouds(_)
        | Done::CloudSizes(_)
        | Done::CloudDisconnected(_)
        | Done::CloudServerCreated(_)
        | Done::CloudServerDestroyed(_)
        | Done::ServerRemoved(_)
        | Done::ServerDrained(_)
        | Done::ServerUndrained(_)
        | Done::SshKey(_)
        | Done::CloudChanged(..)
        | Done::Activity(_)
        | Done::GitHubRepos(_) => access_and_clouds(done),
        Done::EnvList(..)
        | Done::EnvChanged(..)
        | Done::EnvValues(..)
        | Done::EnvCopied(..)
        | Done::EnvExported(..) => crate::output_env::said(done),
        Done::Logs(..) | Done::BuildLog(..) | Done::Metrics(..) | Done::Uptime(..) => observed(done),
        Done::DomainAdded(..)
        | Done::Domains(..)
        | Done::DomainRemoved(..)
        | Done::BypassCreated(..)
        | Done::BypassList(..)
        | Done::BypassRevoked(..) => domains_and_bypass(done),
        Done::Storage(..) | Done::StoragePolicy(_) | Done::Rollout(..) | Done::SecretKey(_) => kept(done),
    }
}

fn kept(done: &Done) -> String {
    match done {
        Done::Storage(said, status) => crate::storage::text(*said, status),
        Done::StoragePolicy(policy) => crate::storage::policy_text(policy),
        Done::Rollout(view, now) => crate::agents::text(view, *now),
        Done::SecretKey(view) => crate::secret_key::text(view),
        _ => unreachable!("kept arms only"),
    }
}

fn platform(done: &Done) -> String {
    match done {
        Done::Edge(done) => crate::edge::text(done),
        Done::Abuse(done) => crate::abuse::text(done),
        Done::Billing(done) => crate::billing::text(done),
        Done::Referrals(done) => crate::referrals::text(done),
        Done::ShareLinks(done) => crate::share_links::text(done, crate::now_millis()),
        Done::AppKey(done) => crate::app_key::text(done, crate::now_millis()),
        Done::Diagnosis(diagnosis) => crate::diagnose::text(diagnosis),
        _ => unreachable!("platform arms only"),
    }
}

/// What a project's apps printed and did, and whether its production answers.
fn observed(done: &Done) -> String {
    match done {
        Done::Logs(project, view) if view.lines.is_empty() => {
            format!("Nothing in {project}'s logs yet: its processes have printed nothing a server has sent.")
        }
        Done::Logs(_, view) => view.lines.iter().map(log_line).collect::<Vec<_>>().join("\n"),
        Done::BuildLog(deployment, view) if view.lines.is_empty() => format!(
            "Nothing of {deployment}'s build is kept: it has not started, printed nothing, or is older than the \
             project's 50 newest builds."
        ),
        Done::BuildLog(_, view) => view.lines.iter().map(build_line).collect::<Vec<_>>().join("\n"),
        Done::Metrics(project, minutes, view) => crate::metrics::text(project, *minutes, view),
        Done::Uptime(project, now, view) => crate::uptime::text(project, view, *now),
        _ => String::new(),
    }
}

/// `04:50:01  web     rev_abc  the line`: the time (UTC), the process and its revision, then the line.
pub(crate) fn log_line(line: &LogLineView) -> String {
    let seconds = (line.at / 1_000) % 86_400;
    let time = format!("{:02}:{:02}:{:02}", seconds / 3_600, seconds / 60 % 60, seconds % 60);
    format!("{time}  {:<7} {}  {}", line.process, line.revision, line.text)
}

/// `04:50:01  the line`: a build's lines are all its own, so the time (UTC) and the line.
fn build_line(line: &LogLineView) -> String {
    let seconds = (line.at / 1_000) % 86_400;
    format!("{:02}:{:02}:{:02}  {}", seconds / 3_600, seconds / 60 % 60, seconds % 60, line.text)
}

pub(crate) fn json(done: &Done) -> String {
    let value = match done {
        Done::Created(project) | Done::Project(project) | Done::Updated(project, _) => {
            serde_json::to_string_pretty(project)
        }
        Done::Projects(projects) => serde_json::to_string_pretty(projects),
        Done::ProjectDeleted(gone) => serde_json::to_string_pretty(gone),
        Done::Deploying(_, d) | Done::Live(_, d) => serde_json::to_string_pretty(d),
        Done::DeployPlan(_, plan) => serde_json::to_string_pretty(plan),
        Done::Folder(done) => crate::deploy::json(done),
        Done::Linked(project, path) => {
            serde_json::to_string_pretty(&serde_json::json!({ "project": project, "linked_in": path }))
        }
        Done::Deployments(list) => serde_json::to_string_pretty(list),
        Done::Servers(list, _) => serde_json::to_string_pretty(list),
        Done::LoggedIn(signed) => serde_json::to_string_pretty(&serde_json::json!({
            "login": signed.login, "kept_in": signed.kept_in, "expires_at": signed.expires_at
        })),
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
        Done::Firewall(view, _) => serde_json::to_string_pretty(view),
        Done::Networks(done) => crate::networks::json(done),
        Done::Marketplace(done) => crate::marketplace::json(done),
        Done::Jobs(done, _) => crate::jobs::json(done),
        Done::Blobs(done, _) => crate::blobs::json(done),
        Done::Shared(_, link) => serde_json::to_string_pretty(link),
        Done::CloudConnected(view) | Done::CloudChanged(view, _) => serde_json::to_string_pretty(view),
        Done::Clouds(views) => serde_json::to_string_pretty(views),
        Done::CloudSizes(view) => serde_json::to_string_pretty(view),
        Done::CloudDisconnected(gone) => serde_json::to_string_pretty(gone),
        Done::CloudServerCreated(server) => serde_json::to_string_pretty(server),
        Done::CloudServerDestroyed(gone) => serde_json::to_string_pretty(gone),
        Done::ServerRemoved(gone) => serde_json::to_string_pretty(gone),
        Done::ServerDrained(drained) => serde_json::to_string_pretty(drained),
        Done::ServerUndrained(undrained) => serde_json::to_string_pretty(undrained),
        Done::SshKey(done) => crate::servers::json(done),
        Done::Activity(entries) => serde_json::to_string_pretty(entries),
        Done::Edge(done) => crate::edge::json(done),
        Done::Abuse(done) => crate::abuse::json(done),
        Done::Billing(done) => crate::billing::json(done),
        Done::Referrals(done) => crate::referrals::json(done),
        Done::Alerts(done) => crate::alerts::json(done),
        Done::Webhooks(done) => crate::webhooks::json(done),
        Done::ShareLinks(done) => crate::share_links::json(done),
        Done::AppKey(done) => crate::app_key::json(done),
        Done::GitHubRepos(listed) => serde_json::to_string_pretty(listed),
        Done::MemberRemoved(removed) => serde_json::to_string_pretty(removed),
        Done::EnvList(_, list) => serde_json::to_string_pretty(list),
        Done::EnvChanged(_, changed) => serde_json::to_string_pretty(changed),
        Done::EnvValues(_, values) => serde_json::to_string_pretty(values),
        Done::EnvCopied(_, copied) => serde_json::to_string_pretty(copied),
        Done::EnvExported(_, exported) => serde_json::to_string_pretty(exported),
        Done::Logs(_, view) | Done::BuildLog(_, view) => serde_json::to_string_pretty(view),
        Done::Metrics(_, _, view) => serde_json::to_string_pretty(view),
        Done::Uptime(_, _, view) => serde_json::to_string_pretty(view),
        Done::DomainAdded(_, d) => serde_json::to_string_pretty(d),
        Done::Domains(_, list) => serde_json::to_string_pretty(list),
        Done::DomainRemoved(_, r) => serde_json::to_string_pretty(r),
        Done::BypassCreated(_, created) => serde_json::to_string_pretty(created),
        Done::BypassList(_, list) => serde_json::to_string_pretty(list),
        Done::BypassRevoked(_, r) => serde_json::to_string_pretty(r),
        Done::Storage(_, status) => serde_json::to_string_pretty(status),
        Done::StoragePolicy(policy) => serde_json::to_string_pretty(policy),
        Done::Rollout(view, _) => serde_json::to_string_pretty(view),
        Done::SecretKey(view) => serde_json::to_string_pretty(view),
        Done::Diagnosis(diagnosis) => serde_json::to_string_pretty(diagnosis),
    };
    value.unwrap_or_else(|error| format!("{{\"code\":\"internal\",\"message\":\"{error}\"}}"))
}

pub(crate) fn json_error(error: &ApiError) -> String {
    serde_json::to_string_pretty(error).unwrap_or_else(|_| error.message.clone())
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

fn members(list: &MemberList) -> String {
    if list.members.is_empty() {
        return "No members yet. Add one by GitHub login with `weft members add <login>`.".to_owned();
    }
    let shown = |member: &MemberView| match &member.invited_by {
        Some(by) => format!("{} (asked by {by}, not on the team yet)", member.login),
        None => member.login.clone(),
    };
    list.members.iter().map(shown).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod tests;

/// What `weft projects delete` says: that the project is gone, and each custom domain that pointed at it.
fn deleted(gone: &weft_contracts::ProjectDeleted) -> String {
    let mut lines = vec![format!(
        "Deleted {}. Its deployments, variables and domains are gone, its apps stop within seconds, and its servers \
         get their memory back. Builds, caches and files it kept in a bucket of the team's own stay there.",
        gone.name
    )];
    for domain in &gone.domains {
        lines.push(format!("{domain} pointed at it: remove its DNS record."));
    }
    lines.join("\n")
}

/// A project created, shown, or deleted.
fn projects_said(done: &Done) -> String {
    match done {
        Done::Created(project) => {
            format!("Created {}\n{}", project.name, crate::project_words::details(project))
        }
        Done::Project(project) => format!("{}\n{}", project.name, crate::project_words::details(project)),
        Done::ProjectDeleted(gone) => deleted(gone),
        _ => String::new(),
    }
}
