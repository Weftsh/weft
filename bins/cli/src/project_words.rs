//! A project's settings as `weft projects get`, `create` and `update` print them under its name.

use weft_contracts::ProjectView;
use weft_domain::BuildSetting;

pub(crate) fn details(project: &ProjectView) -> String {
    let root = project.root_directory.as_deref().unwrap_or("(the repository's root)");
    let (repo, branch, url) = (&project.repo, &project.production_branch, &project.url);
    let previews = if project.branch_previews_enabled { "on" } else { "off" };
    let auto = if project.auto_deploy { "on" } else { "off" };
    let worker = if project.worker_only { "on" } else { "off" };
    let mut lines = format!(
        "  repo    {repo}\n  root    {root}\n  branch  {branch}\n  url     {url}\n  previews  {previews}\n  auto-deploy  {auto}\n  worker-only  {worker}"
    );
    // A control plane older than decision 0051 does not say.
    if let Some(freeze) = &project.freeze {
        let previews = idle("previews", freeze.previews_after_minutes, &freeze.previews);
        let production = idle("production", freeze.production_after_minutes, &freeze.production);
        lines.push_str(&format!("\n  freeze  {previews}; {production}"));
    }
    lines.push_str(&build_lines(&project.build));
    if let Some(down) = &project.taken_down {
        lines.push_str(&format!("\n  {} was {}", project.name, down.said));
    }
    lines
}

/// The project's own build settings (decision 0098): one line for each when it sets any, else one saying the build
/// is the repository's or its framework's.
fn build_lines(build: &weft_domain::ProjectBuild) -> String {
    const THEIRS: &str = "(the repository's or its framework's)";
    if build.is_empty() {
        return format!("\n  build   {THEIRS}");
    }
    [
        ("install", BuildSetting::Install),
        ("build", BuildSetting::Build),
        ("output", BuildSetting::Output),
        ("dev", BuildSetting::Dev),
        ("dockerfile", BuildSetting::Dockerfile),
        ("node", BuildSetting::Node),
    ]
    .into_iter()
    .map(|(label, setting)| format!("\n  {label:<7} {}", build.get(setting).unwrap_or(THEIRS)))
    .collect()
}

/// When `what` freezes, in words: "previews after 15 idle minutes (default)", "production stays on".
fn idle(what: &str, minutes: Option<u64>, setting: &str) -> String {
    let when = match minutes {
        Some(1) => format!("{what} after 1 idle minute"),
        Some(minutes) => format!("{what} after {minutes} idle minutes"),
        None if what == "previews" => "previews stay on".to_owned(),
        None => format!("{what} stays on"),
    };
    if setting == "default" { format!("{when} (default)") } else { when }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `weft projects create ... --dockerfile apps/web/Dockerfile` printed "dockerfileapps/web/Dockerfile".
    #[test]
    fn keeps_every_build_setting_apart_from_its_name() {
        let mut build = weft_domain::ProjectBuild::default();
        build.set(BuildSetting::Dockerfile, "apps/web/Dockerfile").unwrap();
        let lines = build_lines(&build);
        assert!(lines.contains("\n  dockerfile apps/web/Dockerfile"), "{lines}");
        assert!(lines.contains("\n  install (the repository's or its framework's)"), "{lines}");
    }
}
