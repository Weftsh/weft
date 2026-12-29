//! The line under a deployment whose app went over its memory: which limit it had, when it last did and how often, and
//! the commands that give it more, where they leave production the code it serves. No figure is named: the most a team's servers have may be less than twice the limit,
//! and more than they have is refused (decision 1878).

use weft_contracts::DeploymentView;
use weft_domain::placement::MOST_MEMORY_MB;
use weft_domain::sh_quoted;

/// The project whose deployments are listed.
#[derive(Debug)]
pub(crate) struct ListOf {
    pub(crate) project: String,
    /// Asked for only where a deployment went over its memory: the branch that `weft deploy <project>` deploys.
    pub(crate) production_branch: Option<String>,
    /// The time now, in milliseconds since the epoch.
    pub(crate) now: u64,
}

/// Whether any of `list` went over its memory these 24 hours, so that [`line`] needs the production branch.
pub(crate) fn any(list: &[DeploymentView]) -> bool {
    list.iter().any(|d| d.app.as_ref().is_some_and(|app| app.over_memory.is_some()))
}

/// What is said of `d`, one of `of`'s; nothing where its app stayed within its memory these 24 hours.
pub(crate) fn line(of: &ListOf, d: &DeploymentView) -> Option<String> {
    let over = d.app.as_ref()?.over_memory?;
    let mut line = format!(
        "went over its {} MB of memory {} and was started again",
        over.limit_mb,
        ago(of.now.saturating_sub(over.last))
    );
    if over.times > 1 {
        line.push_str(&format!(" ({} times in the last 24 hours)", over.times));
    }
    if over.limit_mb >= u64::from(MOST_MEMORY_MB) {
        return Some(line);
    }
    let set = format!("`weft projects update {}", of.project);
    line.push_str(&match deploy_again(of, d) {
        // The setting that holds it: a preview that production serves is held to production's (`runs_as_production`).
        Some(deploy) if d.runs_as_production => {
            format!(". To give it more: {set} --memory-production <MB>`, then {deploy}")
        }
        Some(deploy) => format!(". To give it more: {set} --memory-previews <MB>`, then {deploy}"),
        None => format!(". To give production's next deploys more: {set} --memory-production <MB>`"),
    });
    Some(line)
}

/// The commands that deploy again what `d` runs. None is named that would put other code in production's place: a
/// deploy of the production branch is, under what production serves of that branch, and nowhere else.
fn deploy_again(of: &ListOf, d: &DeploymentView) -> Option<String> {
    let project = &of.project;
    let branch = sh_quoted(&d.branch);
    let of_production_branch = d.branch == *of.production_branch.as_ref()?;
    // Only a folder's deploy has no commit.
    match (d.production, &d.commit) {
        (true, None) => Some(format!("`weft deploy {project} --folder <folder>`")),
        (true, Some(_)) if of_production_branch => Some(format!("`weft deploy {project}`")),
        // A promoted preview, or a branch that was the production branch: a deploy of it is a preview, to promote. By
        // its commit, as the branch may have moved on since, or be gone.
        (true, Some(commit)) => Some(format!(
            "`weft deploy {project} --branch {branch} --commit {commit}` and, once that is ready, `weft promote \
             {project} <its id>`"
        )),
        // A build that production has left, or a preview of what is the production branch now: a deploy of either
        // would take the place of what production serves.
        (false, _) if d.runs_as_production || of_production_branch => None,
        (false, Some(_)) => Some(format!("`weft deploy {project} --branch {branch}`")),
        (false, None) => Some(format!("`weft deploy {project} --branch {branch} --folder <folder>`")),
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

    use super::ListOf;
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
        let of = ListOf { project: "shop".to_owned(), production_branch: Some("main".to_owned()), now: NOW };
        Done::Deployments(of, vec![serde_json::from_value(d).unwrap()])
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

    /// What the line says to do: all that comes after how often it went over.
    fn told(more: serde_json::Value) -> String {
        under(more).pop().unwrap().split_once("24 hours). ").unwrap().1.to_owned()
    }

    #[test]
    fn what_production_serves_of_its_branch_is_told_productions_setting_and_a_deploy() {
        assert_eq!(
            told(json!({"branch": "main", "production": true, "runs_as_production": true})),
            "To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop`"
        );
    }

    /// A promoted preview's build, a preview that production serves since before decision 0248, and what a branch
    /// deployed while it was the production branch: `weft deploy shop` would put the production branch in its place.
    #[test]
    fn what_production_serves_of_another_branch_is_told_to_deploy_its_commit_and_promote_that() {
        for promoted_from in [json!("rev_0"), json!(null)] {
            let serves =
                json!({"production": true, "runs_as_production": true, "promoted_from": promoted_from});
            assert_eq!(
                told(serves),
                "To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop \
                 --branch feature/login --commit 1a2b` and, once that is ready, `weft promote shop <its id>`"
            );
        }
    }

    /// A folder's deploy has no commit: the repository would be put in its place.
    #[test]
    fn a_folders_deploy_is_told_to_deploy_the_folder_again() {
        for (production, setting, deploy) in [
            (true, "--memory-production", "weft deploy shop --folder <folder>"),
            (false, "--memory-previews", "weft deploy shop --branch feature/login --folder <folder>"),
        ] {
            assert_eq!(
                told(json!({"commit": null, "production": production, "runs_as_production": production})),
                format!("To give it more: `weft projects update shop {setting} <MB>`, then `{deploy}`")
            );
        }
    }

    /// Every state a row can be in: no deploy is named that would replace what production serves with other code. A
    /// deploy is production's when it names no branch, or the production branch.
    #[test]
    fn no_command_puts_other_code_in_productions_place() {
        let yes_or_no = [true, false];
        for (branch, production) in ["main", "feature/login"].iter().flat_map(|b| yes_or_no.map(|p| (*b, p)))
        {
            for (as_production, commit) in yes_or_no.iter().flat_map(|a| yes_or_no.map(|c| (*a, c))) {
                let commit = commit.then_some("1a2b");
                // What production serves is held to its settings.
                let as_production = as_production || production;
                let row = json!({"branch": branch, "production": production, "runs_as_production": as_production,
                    "commit": commit});
                let told = told(row.clone());
                let productions = told
                    .split('`')
                    .filter(|said| said.starts_with("weft deploy shop"))
                    .any(|deploy| !deploy.contains("--branch") || deploy.contains("--branch main"));
                let keeps_its_code = production && (branch == "main" || commit.is_none());
                assert_eq!(productions, keeps_its_code, "{row}: {told}");
                let named = told.contains("weft deploy");
                assert_eq!(named, production || !(as_production || branch == "main"), "{row}: {told}");
                assert_eq!(told.contains("--memory-production"), as_production || !named, "{row}: {told}");
            }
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
