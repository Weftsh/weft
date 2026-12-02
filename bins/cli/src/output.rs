//! What the CLI prints: short text for people, the API's own JSON for programs.

use weft_contracts::{
    ApiError, DeploymentStatus, DeploymentView, EnvChanged, EnvList, EnvValues, ImportReport, LogLineView,
    MemberList, ProjectView, ServerView,
};

use crate::Done;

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
        Done::LoggedIn(login, path) => format!("Signed in as {login}. Your token is kept in {path}."),
        Done::LoggedOut(true) => "Signed out: the token for this control plane is forgotten.".to_owned(),
        Done::LoggedOut(false) => "There was no token for this control plane to forget.".to_owned(),
        Done::WhoAmI(who) => match &who.login {
            Some(login) => format!("{login} (a member of this team)"),
            None => "the operator's token (WEFT_TOKEN)".to_owned(),
        },
        Done::MemberAdded(added) if added.added => {
            format!("Added {}: they can sign in with GitHub, use the API and open previews.", added.login)
        }
        Done::MemberAdded(added) => format!("{} is a member already.", added.login),
        Done::Members(list) => members(list),
        Done::Imported(report) => imported(report),
        Done::MemberRemoved(removed) if removed.removed => {
            format!("Removed {}: their tokens and sessions stop working now.", removed.login)
        }
        Done::MemberRemoved(removed) => format!("{} was not a member.", removed.login),
        Done::EnvList(project, list) if list.variables.is_empty() => {
            format!("{project} has no variables yet. Set one with `weft env set {project} <NAME> <value>`.")
        }
        Done::EnvList(_, list) => env_table(list),
        Done::EnvChanged(project, changed) => env_changed(project, changed),
        Done::EnvValues(project, values) => dotenv(project, values),
        Done::Logs(project, view) if view.lines.is_empty() => {
            format!("Nothing in {project}'s logs yet: its processes have printed nothing a server has sent.")
        }
        Done::Logs(_, view) => view.lines.iter().map(log_line).collect::<Vec<_>>().join("\n"),
        Done::DomainAdded(project, d) => format!(
            "Added {} to {project}.\nPoint its DNS at the server running {project} (an A or AAAA record, or a CNAME \
             to its address); production answers on it from then on.\n  url   {}",
            d.domain, d.url
        ),
        Done::Domains(project, list) if list.domains.is_empty() => {
            format!("{project} has no custom domains. Add one with `weft domains add {project} <domain>`.")
        }
        Done::Domains(_, list) => list.domains.iter().map(|d| d.domain.clone()).collect::<Vec<_>>().join("\n"),
        Done::DomainRemoved(project, r) if r.removed => format!("Removed {} from {project}.", r.domain),
        Done::DomainRemoved(project, r) => format!("{project} has no domain {}: nothing changed.", r.domain),
        Done::BypassCreated(project, created) => format!(
            "{}\nA bypass token for {project}'s {}, shown this once: keep it in your CI's secrets.\nSend it in the \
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
        Done::BypassRevoked(project, r) => format!("{project} has no bypass token {}: nothing changed.", r.id),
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
        Done::Deployments(list) => serde_json::to_string_pretty(list),
        Done::Servers(list, _) => serde_json::to_string_pretty(list),
        Done::LoggedIn(login, path) => {
            serde_json::to_string_pretty(&serde_json::json!({ "login": login, "kept_in": path }))
        }
        Done::LoggedOut(forgotten) => {
            serde_json::to_string_pretty(&serde_json::json!({ "forgotten": forgotten }))
        }
        Done::WhoAmI(who) => serde_json::to_string_pretty(who),
        Done::MemberAdded(added) => serde_json::to_string_pretty(added),
        Done::Members(list) => serde_json::to_string_pretty(list),
        Done::Imported(report) => serde_json::to_string_pretty(report),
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

fn env_changed(project: &str, changed: &EnvChanged) -> String {
    match changed.removed {
        Some(true) => format!("Removed {} from {project}. It applies from the next deploy.", changed.name),
        Some(false) => format!("{project} has no variable {}: nothing changed.", changed.name),
        None => format!(
            "Set {} for {} on {project}. It applies from the next deploy.",
            changed.name,
            changed.environments.join(", ")
        ),
    }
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

fn servers(list: &[ServerView], now: u64) -> String {
    let id_width = list.iter().map(|s| s.id.len()).max().unwrap_or(0).max(2);
    let version_width = list.iter().map(|s| s.agent_version.len()).max().unwrap_or(0).max(5);
    let mut lines =
        vec![format!("{:<id_width$}  {:<version_width$}  {:<7}  LAST SEEN", "ID", "AGENT", "STATUS")];
    lines.extend(list.iter().map(|s| {
        let ago = now.saturating_sub(s.last_seen) / 1000;
        let when = match ago {
            0..=59 => format!("{ago}s ago"),
            60..=3599 => format!("{}m ago", ago / 60),
            _ => format!("{}h ago", ago / 3600),
        };
        format!("{:<id_width$}  {:<version_width$}  {:<7}  {when}", s.id, s.agent_version, s.status)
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
mod tests {
    use super::*;

    fn project(name: &str) -> ProjectView {
        ProjectView {
            id: format!("prj_{name}"),
            name: name.to_owned(),
            repo: format!("acme/{name}"),
            root_directory: None,
            url: format!("https://{name}.weft.test"),
            created_at: 1,
        }
    }

    #[test]
    fn prints_a_created_project_with_its_url() {
        assert_eq!(
            text(&Done::Created(project("shop"))),
            "Created shop\n  repo  acme/shop\n  root  (the repository's root)\n  url   https://shop.weft.test"
        );
    }

    #[test]
    fn lines_projects_up_in_columns() {
        let printed = text(&Done::Projects(vec![project("shop"), project("blog-v2")]));
        assert_eq!(
            printed,
            "NAME     REPO          URL\nshop     acme/shop     https://shop.weft.test\nblog-v2  acme/blog-v2  https://blog-v2.weft.test"
        );
    }

    #[test]
    fn says_what_to_do_when_there_are_no_projects() {
        assert!(text(&Done::Projects(vec![])).contains("weft projects create"));
    }

    fn deployment(id: &str, branch: &str, status: DeploymentStatus, production: bool) -> DeploymentView {
        DeploymentView {
            id: id.to_owned(),
            branch: branch.to_owned(),
            commit: None,
            status,
            error: None,
            warnings: Vec::new(),
            production,
            url: format!("https://{id}.test"),
            created_at: 1,
        }
    }

    #[test]
    fn marks_the_deployment_production_serves() {
        let printed = text(&Done::Deployments(vec![
            deployment("rev_2", "feature/x", DeploymentStatus::Building, false),
            deployment("rev_1", "main", DeploymentStatus::Ready, true),
        ]));
        assert_eq!(
            printed,
            "  ID     BRANCH     STATUS    URL\n  rev_2  feature/x  building  https://rev_2.test\n* rev_1  main       ready     https://rev_1.test\n* production"
        );
    }

    #[test]
    fn shows_each_server_with_how_long_ago_it_called() {
        let server = |id: &str, status: &str, last_seen: u64| ServerView {
            id: id.to_owned(),
            agent_version: "0.1.0".to_owned(),
            status: status.to_owned(),
            first_seen: 0,
            last_seen,
        };
        let printed = text(&Done::Servers(
            vec![server("srv_1", "online", 95_000), server("srv_2", "offline", 0)],
            100_000,
        ));
        assert_eq!(
            printed,
            "ID     AGENT  STATUS   LAST SEEN\nsrv_1  0.1.0  online   5s ago\nsrv_2  0.1.0  offline  1m ago"
        );
    }

    #[test]
    fn says_why_a_deployment_failed_under_it() {
        let mut failed = deployment("rev_3", "main", DeploymentStatus::Failed, false);
        failed.error =
            Some("`npm run build` exited with 1:\n> next build\nError: Cannot find module 'react'\n".into());
        let printed = text(&Done::Deployments(vec![failed]));
        assert!(
            printed.ends_with("failed    https://rev_3.test\n    Error: Cannot find module 'react'"),
            "{printed}"
        );
    }

    #[test]
    fn shows_the_production_legend_only_when_something_is_in_production() {
        let printed =
            text(&Done::Deployments(vec![deployment("rev_1", "main", DeploymentStatus::Building, false)]));
        assert!(!printed.contains("* production"), "{printed}");
    }

    #[test]
    fn prints_json_a_program_can_read_back() {
        let printed = json(&Done::Project(project("shop")));
        assert_eq!(serde_json::from_str::<ProjectView>(&printed).unwrap(), project("shop"));
    }

    #[test]
    fn writes_a_dotenv_file_quoting_only_what_needs_it() {
        let values = EnvValues {
            environment: "production".to_owned(),
            values: [
                ("DATABASE_URL", "postgres://u:p@db:5432/shop?sslmode=require"),
                ("GREETING", "hello world"),
                ("TRICKY", "say \"hi\"\nthen $HOME\\"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        };
        assert_eq!(
            dotenv("shop", &values),
            "# weft env pull shop --environment production\n\
             DATABASE_URL=postgres://u:p@db:5432/shop?sslmode=require\n\
             GREETING=\"hello world\"\n\
             TRICKY=\"say \\\"hi\\\"\\nthen \\$HOME\\\\\""
        );
    }
}
