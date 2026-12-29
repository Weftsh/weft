//! The line under a deployment whose app went over its memory: which limit it had, when it last did and how often, and
//! the command that gives it more. No figure is named: the most a team's servers have may be less than twice the limit,
//! and more than they have is refused (decision 1878).

use weft_contracts::DeploymentView;
use weft_domain::placement::MOST_MEMORY_MB;
use weft_domain::sh_quoted;

/// What is said at `now` of `d`, one of `project`'s; nothing where its app stayed within its memory these 24 hours.
pub(crate) fn line(project: &str, d: &DeploymentView, now: u64) -> Option<String> {
    let over = d.app.as_ref()?.over_memory?;
    let mut line = format!(
        "went over its {} MB of memory {} and was started again",
        over.limit_mb,
        ago(now.saturating_sub(over.last))
    );
    if over.times > 1 {
        line.push_str(&format!(" ({} times in the last 24 hours)", over.times));
    }
    if over.limit_mb >= u64::from(MOST_MEMORY_MB) {
        return Some(line);
    }
    // The setting that holds it, which is not always where production points: a rollback leaves a newer build that is
    // production's still (`runs_as_production`).
    let setting = if d.runs_as_production { "--memory-production" } else { "--memory-previews" };
    let (deploy, promote) = deploy_again(project, d);
    line.push_str(&format!(
        ". To give it more: `weft projects update {project} {setting} <MB>`, then `{deploy}`{promote}"
    ));
    Some(line)
}

/// The command that deploys what `d` runs again, and what is left to do after it. A bare `weft deploy` would put the
/// production branch in the place of a promoted preview, and the repository in the place of a folder.
fn deploy_again(project: &str, d: &DeploymentView) -> (String, String) {
    let mut deploy = format!("weft deploy {project}");
    let promoted = d.promoted_from.is_some();
    if promoted || !d.runs_as_production {
        deploy.push_str(&format!(" --branch {}", sh_quoted(&d.branch)));
    }
    match &d.commit {
        // By its commit: the branch may have moved on since, or be gone.
        Some(commit) if promoted => {
            deploy.push_str(&format!(" --commit {commit}"));
            (deploy, format!(" and, once that is ready, `weft promote {project} <its id>`"))
        }
        Some(_) => (deploy, String::new()),
        // Only a folder's deploy has none.
        None => (format!("{deploy} --folder <folder>"), String::new()),
    }
}

/// "just now" under a minute, then whole minutes under an hour, then whole hours, each rounded down.
fn ago(ms: u64) -> String {
    let (n, unit) = match ms / 60_000 {
        0 => return "just now".to_owned(),
        minutes @ 1..60 => (minutes, "minute"),
        minutes => (minutes / 60, "hour"),
    };
    if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Done;
    use crate::output::{json as as_json, text};

    const NOW: u64 = 1_798_502_400_000;
    const MINUTE: u64 = 60_000;

    /// The list with one deployment: a running preview of feature/login, with `more` in place of what it says of itself.
    fn listed(more: serde_json::Value) -> Done {
        let mut d = json!({
            "id": "rev_1", "branch": "feature/login", "status": "ready", "production": false, "created_at": 0,
            "commit": "1a2b", "url": "https://login.test", "app": app(128, 4 * MINUTE, 3)
        });
        let more: serde_json::Map<String, serde_json::Value> = serde_json::from_value(more).unwrap();
        d.as_object_mut().unwrap().extend(more);
        Done::Deployments("shop".to_owned(), vec![serde_json::from_value(d).unwrap()], NOW)
    }

    fn app(limit_mb: u64, ago: u64, times: u64) -> serde_json::Value {
        let over = json!({"last": NOW - ago, "limit_mb": limit_mb, "times": times});
        json!({"state": "running", "server": "srv_1", "over_memory": over})
    }

    /// The lines under the deployment's row.
    fn under(more: serde_json::Value) -> Vec<String> {
        let printed = text(&listed(more));
        printed.lines().filter_map(|line| line.strip_prefix("    ")).map(str::to_owned).collect()
    }

    #[test]
    fn a_preview_is_told_the_previews_setting_and_a_deploy_of_its_branch() {
        assert_eq!(
            text(&listed(json!({}))),
            "  ID     BRANCH         STATUS    URL\n  rev_1  feature/login  running   https://login.test\n    \
             went over its 128 MB of memory 4 minutes ago and was started again (3 times in the last 24 hours). To \
             give it more: `weft projects update shop --memory-previews <MB>`, then `weft deploy shop --branch \
             feature/login`"
        );
    }

    /// Production's own, and the newer build that a rollback left (#1974).
    #[test]
    fn what_runs_as_production_is_told_productions_setting() {
        for production in [true, false] {
            assert_eq!(
                under(json!({"branch": "main", "production": production, "runs_as_production": true})),
                [
                    "went over its 128 MB of memory 4 minutes ago and was started again (3 times in the last 24 hours). \
                  To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop`"
                ]
            );
        }
    }

    /// `weft deploy shop` would put the production branch in its place: its own commit is deployed and promoted again.
    #[test]
    fn a_promoted_build_is_told_to_deploy_its_commit_and_promote_that() {
        let promoted = json!({"production": true, "runs_as_production": true, "promoted_from": "rev_0"});
        let lines = under(promoted);
        assert!(
            lines[1].ends_with(
                "To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop \
                 --branch feature/login --commit 1a2b` and, once that is ready, `weft promote shop <its id>`"
            ),
            "{lines:?}"
        );
    }

    /// A folder's deploy has no commit: the repository would be put in its place.
    #[test]
    fn a_folders_deploy_is_told_to_deploy_the_folder_again() {
        for (production, setting, deploy) in [
            (true, "--memory-production", "weft deploy shop --folder <folder>"),
            (false, "--memory-previews", "weft deploy shop --branch feature/login --folder <folder>"),
        ] {
            let lines = under(json!({"commit": null, "runs_as_production": production}));
            let told =
                format!("To give it more: `weft projects update shop {setting} <MB>`, then `{deploy}`");
            assert!(lines[0].ends_with(&told), "{lines:?}");
        }
    }

    #[test]
    fn once_has_no_brackets_and_the_most_there_is_no_command() {
        let once = under(json!({"app": app(65_535, 0, 1)}));
        assert!(
            once[0].starts_with("went over its 65535 MB of memory just now and was started again. To give"),
            "{once:?}"
        );
        assert_eq!(
            under(json!({"app": app(65_536, 0, 2)})),
            [
                "went over its 65536 MB of memory just now and was started again (2 times in the last 24 hours)"
            ]
        );
        assert_eq!(
            under(json!({"app": app(65_536, 0, 1)})),
            ["went over its 65536 MB of memory just now and was started again"]
        );
    }

    #[test]
    fn says_how_long_ago_in_whole_minutes_and_hours() {
        let hour = 60 * MINUTE;
        for (ms, said) in [
            (0, "just now"),
            (MINUTE - 1, "just now"),
            (MINUTE, "1 minute ago"),
            (2 * MINUTE - 1, "1 minute ago"),
            (4 * MINUTE, "4 minutes ago"),
            (hour - 1, "59 minutes ago"),
            (hour, "1 hour ago"),
            (2 * hour - 1, "1 hour ago"),
            (3 * hour, "3 hours ago"),
            (24 * hour - 1, "23 hours ago"),
        ] {
            assert_eq!(super::ago(ms), said, "{ms} ms");
        }
        let mut ahead = app(128, 0, 1);
        ahead["over_memory"]["last"] = json!(NOW + 5_000);
        assert!(under(json!({"app": ahead}))[0].contains("of memory just now and"));
    }

    #[test]
    fn comes_after_what_an_idle_or_frozen_app_is_doing() {
        for (state, first) in [("frozen", "frozen: "), ("idle", "idle for 10 minutes: ")] {
            let mut app = app(128, MINUTE, 1);
            app["state"] = json!(state);
            app["freeze_after_seconds"] = json!(900);
            app["freezes_in_seconds"] = json!(300);
            let lines = under(json!({"app": app}));
            assert!(lines[0].starts_with(first) && lines[1].starts_with("went over its 128 MB"), "{lines:?}");
        }
    }

    #[test]
    fn a_removed_deployment_has_no_such_line_nor_has_one_that_does_not_say() {
        assert_eq!(under(json!({"removed_at": 9, "removed_by": "ada"})), ["removed by ada"]);
        assert!(under(json!({"app": {"state": "running", "server": "srv_1"}})).is_empty());
        assert!(under(json!({"app": null})).is_empty());
    }

    /// A branch may be named what a shell would run.
    #[test]
    fn a_branch_a_shell_would_read_is_quoted() {
        let lines = under(json!({"branch": "x;$(reboot)"}));
        assert!(lines[0].ends_with("`weft deploy shop --branch 'x;$(reboot)'`"), "{lines:?}");
    }

    #[test]
    fn json_is_what_the_api_said() {
        let said: serde_json::Value = serde_json::from_str(&as_json(&listed(json!({})))).unwrap();
        assert_eq!(said[0]["app"]["over_memory"], app(128, 4 * MINUTE, 3)["over_memory"]);
        assert!(said[0].get("project").is_none() && said.as_array().unwrap().len() == 1, "{said}");
    }
}
