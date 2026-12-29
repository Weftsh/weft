//! A project's settings as `weft projects get`, `create` and `update` print them under its name.

use weft_contracts::{AppMemoryView, MemoryView, ProjectView, StopState, StoppedView};
use weft_domain::BuildSetting;

use crate::done::Stop;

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
    // Nor one from before memory settings.
    if let Some(memory) = &project.memory {
        lines.push_str(&format!("\n  Memory: {}", memory_words(memory)));
    }
    lines.push_str(&build_lines(&project.build));
    if let Some(down) = &project.taken_down {
        lines.push_str(&format!("\n  {} was {}", project.name, down.said));
    }
    if let Some(stop) = stop_said(project) {
        lines.push_str(&format!("\n  {stop}"));
    }
    lines
}

/// What is said of its stop, if it is stopped.
fn stop_said(project: &ProjectView) -> Option<String> {
    project.stopped.as_ref().map(|stopped| format!("{}{}", stopped.said, how_to_start(project, stopped)))
}

/// What `weft projects stop` and `weft projects start` say.
pub(crate) fn stop(project: &ProjectView, stop: Stop) -> String {
    let name = &project.name;
    match (stop, stop_said(project)) {
        (Stop::Stopped, Some(said)) => {
            format!("{said}\nIts variables, domains and deployments stay. A push does not start it.")
        }
        (Stop::Started, _) => {
            format!("Started {name}. What ran before runs again within seconds, and nothing is built.")
        }
        // A stopped one too, where somebody started it again before the answer was put together.
        (Stop::Ran | Stop::Stopped, _) => format!("{name} is not stopped."),
    }
}

/// Said once nothing of it runs, where no deploy is to start it and its team may (decision 1829).
fn how_to_start(project: &ProjectView, stopped: &StoppedView) -> String {
    let ended = stopped.state == StopState::Stopped && stopped.starts_with.is_none();
    if ended && project.taken_down.is_none() {
        format!(". Start it: weft projects start {}", project.name)
    } else {
        String::new()
    }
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

/// "production 128 MB from its next deploy (512 MB now), previews 256 MB".
fn memory_words(memory: &MemoryView) -> String {
    // What to do about an agent is a sentence, which a comma would run on into the previews.
    let between = if memory.production.older_agent.is_some() { "; " } else { ", " };
    let (production, previews) = (&memory.production, &memory.previews);
    [app_memory("production", "its", production), app_memory("previews", "their", previews)].join(between)
}

fn app_memory(what: &str, their: &str, app: &AppMemoryView) -> String {
    let next = app.next_deploy_mb;
    let when = match app.now_mb {
        Some(now) if now != next => format!(" from {their} next deploy ({now} MB now)"),
        _ => String::new(),
    };
    let older = app.older_agent.as_ref().map(|server| {
        let whose = match app.older_agent_mb {
            Some(there) => format!("{server} serves it at {there} MB, as its agent"),
            None => format!("{server}'s agent"),
        };
        format!(": {whose} is from before memory settings. Update it, then deploy")
    });
    format!("{what} {next} MB{when}{}", older.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(next_deploy_mb: u64, now_mb: Option<u64>, older_agent: Option<&str>) -> AppMemoryView {
        let older_agent = older_agent.map(str::to_owned);
        AppMemoryView { setting: "128".to_owned(), next_deploy_mb, now_mb, older_agent, older_agent_mb: None }
    }

    /// Spread to `srv_2`, whose older agent holds it to 512 MB.
    fn spread(now_mb: u64) -> AppMemoryView {
        AppMemoryView { older_agent_mb: Some(512), ..app(128, Some(now_mb), Some("srv_2")) }
    }

    #[test]
    fn says_what_each_has_and_what_its_next_deploy_gets_where_that_differs() {
        for (production, previews, said) in [
            (app(512, None, None), app(256, None, None), "production 512 MB, previews 256 MB"),
            (app(512, Some(512), None), app(256, Some(256), None), "production 512 MB, previews 256 MB"),
            (
                app(128, Some(512), None),
                app(128, Some(256), None),
                "production 128 MB from its next deploy (512 MB now), previews 128 MB from their next deploy (256 MB now)",
            ),
            (
                app(512, Some(512), Some("srv_1")),
                app(256, None, Some("srv_2")),
                "production 512 MB: srv_1's agent is from before memory settings. Update it, then deploy; previews 256 \
                 MB: srv_2's agent is from before memory settings. Update it, then deploy",
            ),
            (
                spread(512),
                app(256, None, None),
                "production 128 MB from its next deploy (512 MB now): srv_2 serves it at 512 MB, as its agent is from \
                 before memory settings. Update it, then deploy; previews 256 MB",
            ),
            (
                spread(128),
                app(256, None, None),
                "production 128 MB: srv_2 serves it at 512 MB, as its agent is from before memory settings. Update it, \
                 then deploy; previews 256 MB",
            ),
        ] {
            assert_eq!(memory_words(&MemoryView { production, previews }), said);
        }
    }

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
