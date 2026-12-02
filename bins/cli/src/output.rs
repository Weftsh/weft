//! What the CLI prints: short text for people, the API's own JSON for programs.

use weft_contracts::{ApiError, ProjectView};

use crate::Done;

pub(crate) fn text(done: &Done) -> String {
    match done {
        Done::Created(project) => format!("Created {}\n{}", project.name, details(project)),
        Done::Project(project) => format!("{}\n{}", project.name, details(project)),
        Done::Projects(projects) if projects.is_empty() => {
            "No projects yet. Create one with `weft projects create <name> --repo <owner/name>`.".to_owned()
        }
        Done::Projects(projects) => table(projects),
    }
}

pub(crate) fn json(done: &Done) -> String {
    let value = match done {
        Done::Created(project) | Done::Project(project) => serde_json::to_string_pretty(project),
        Done::Projects(projects) => serde_json::to_string_pretty(projects),
    };
    value.unwrap_or_else(|error| format!("{{\"code\":\"internal\",\"message\":\"{error}\"}}"))
}

pub(crate) fn json_error(error: &ApiError) -> String {
    serde_json::to_string_pretty(error).unwrap_or_else(|_| error.message.clone())
}

fn details(project: &ProjectView) -> String {
    format!("  repo  {}\n  url   {}", project.repo, project.url)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str) -> ProjectView {
        ProjectView {
            id: format!("prj_{name}"),
            name: name.to_owned(),
            repo: format!("acme/{name}"),
            url: format!("https://{name}.weft.test"),
            created_at: 1,
        }
    }

    #[test]
    fn prints_a_created_project_with_its_url() {
        assert_eq!(
            text(&Done::Created(project("shop"))),
            "Created shop\n  repo  acme/shop\n  url   https://shop.weft.test"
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

    #[test]
    fn prints_json_a_program_can_read_back() {
        let printed = json(&Done::Project(project("shop")));
        assert_eq!(serde_json::from_str::<ProjectView>(&printed).unwrap(), project("shop"));
    }
}
