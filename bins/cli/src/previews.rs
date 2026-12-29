//! `weft previews remove` (decision 0258): a branch's preview removed at once.

use weft_contracts::{ApiError, PreviewRemoved, RemovePreview};

use crate::args::PreviewsCommand;
use crate::client::{Client, segment};
use crate::done::Done;

pub(crate) fn execute(client: &Client, command: PreviewsCommand) -> Result<Done, ApiError> {
    let PreviewsCommand::Remove { project, branch } = command;
    let path = format!("/v1/projects/{}/previews/remove", segment(&project));
    client.post(&path, &RemovePreview { branch }).map(Done::PreviewRemoved)
}

pub(crate) fn text(done: &PreviewRemoved) -> String {
    let branch = &done.branch;
    let mut lines = vec![match done.removed.len() {
        0 => format!("The preview of {branch} was removed already."),
        1 => format!("Removed the preview of {branch}: 1 deployment."),
        n => format!("Removed the preview of {branch}: {n} deployments."),
    }];
    lines.extend(
        done.kept_for_production
            .iter()
            .map(|id| format!("{id} stays for production, which serves it or can be rolled back to it.")),
    );
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deployments(list: &[weft_contracts::DeploymentView]) -> String {
        let of = crate::over_memory::ListOf { project: "shop".to_owned(), production_branch: None, now: 0 };
        crate::tables::deployments(&of, list)
    }

    #[test]
    fn says_how_many_went_and_which_stay_for_production() {
        let removed = |ids: &[&str], kept: &[&str]| {
            let owned = |ids: &[&str]| ids.iter().map(|&id| id.to_owned()).collect();
            let (removed, kept_for_production) = (owned(ids), owned(kept));
            text(&PreviewRemoved { branch: "feature/login".to_owned(), removed, kept_for_production })
        };
        assert_eq!(
            removed(&["rev_2", "rev_1"], &["rev_1"]),
            "Removed the preview of feature/login: 2 deployments.\n\
             rev_1 stays for production, which serves it or can be rolled back to it."
        );
        assert_eq!(removed(&["rev_1"], &[]), "Removed the preview of feature/login: 1 deployment.");
        assert_eq!(removed(&[], &[]), "The preview of feature/login was removed already.");
    }

    #[test]
    fn a_removed_deployment_is_listed_with_no_address_and_by_whom() {
        let made = |removed_by: Option<&str>, production: bool| -> weft_contracts::DeploymentView {
            serde_json::from_value(serde_json::json!({
                "id": "rev_1", "branch": "feature", "status": "ready", "production": production, "created_at": 0,
                "url": "https://feature--shop.test", "removed_at": removed_by.map(|_| 9), "removed_by": removed_by,
                "app": {"state": "failed", "server": "srv_1", "why": "it stopped"}, "waits": "no server yet",
                "smoke": {"status": 200, "millis": 5, "screenshot": "a".repeat(32)}
            }))
            .unwrap()
        };
        assert_eq!(
            deployments(&[made(Some("ada"), false)]),
            "  ID     BRANCH   STATUS    URL\n  rev_1  feature  removed\n    removed by ada\n    \
             smoke test: GET / answered 200 in 5 ms"
        );
        let live = |by| deployments(&[made(by, true)]);
        assert_eq!(live(Some("ada")), live(None), "production's row is as it was");
    }

    /// Its day in UTC, whatever the hour (decision 0258).
    #[test]
    fn a_deployment_whose_branch_was_deleted_is_listed_with_the_day_it_goes() {
        for at in [1_798_502_400_000_u64, 1_798_588_799_999] {
            let goes: weft_contracts::DeploymentView = serde_json::from_value(serde_json::json!({
                "id": "rev_1", "branch": "feature", "status": "ready", "production": false, "created_at": 0,
                "url": "https://feature--shop.test", "goes_at": at
            }))
            .unwrap();
            assert_eq!(
                deployments(&[goes]),
                "  ID     BRANCH   STATUS    URL\n  rev_1  feature  ready     https://feature--shop.test\n    \
                 goes on 2026-12-29: its branch was deleted on GitHub"
            );
        }
    }
}
