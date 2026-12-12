//! `weft share-links` (decision 0186): the share links a project's team made that have not run out, and one revoked
//! alone, in browsers that already opened it too, while the project's other links go on working.

use clap::{Args, Subcommand};
use weft_contracts::{ApiError, ShareLinkList, ShareLinkRecordView, ShareLinkRevoked};

use crate::Done;
use crate::client::{Client, segment};

/// `weft share-links`: lists a project's share links, or revokes one.
#[derive(Debug, Args)]
pub struct ShareLinksArgs {
    #[command(subcommand)]
    pub command: ShareLinksCommand,
}

#[derive(Debug, Clone, Subcommand)]
pub enum ShareLinksCommand {
    /// List a project's share links that have not run out: the branch, who made each and until when, and who revoked
    /// one (never the links themselves)
    List {
        /// The project's name
        project: String,
    },
    /// Stop one share link, in browsers that already opened it too; the project's other links go on working
    Revoke {
        /// The project's name
        project: String,
        /// The link's id (shl_…), from `weft share-links list` or what `weft share` printed
        id: String,
    },
}

/// What `weft share-links` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShareLinksDone {
    Listed(String, ShareLinkList),
    Revoked(String, ShareLinkRevoked),
}

pub(crate) fn execute(client: &Client, command: ShareLinksCommand) -> Result<Done, ApiError> {
    let path = |project: &str| format!("/v1/projects/{}/share-links", segment(project));
    let done = match command {
        ShareLinksCommand::List { project } => {
            let list = client.get(&path(&project))?;
            ShareLinksDone::Listed(project, list)
        }
        ShareLinksCommand::Revoke { project, id } => {
            let revoked = client.delete(&format!("{}/{}", path(&project), segment(&id)))?;
            ShareLinksDone::Revoked(project, revoked)
        }
    };
    Ok(Done::ShareLinks(done))
}

pub(crate) fn json(done: &ShareLinksDone) -> serde_json::Result<String> {
    match done {
        ShareLinksDone::Listed(_, list) => serde_json::to_string_pretty(list),
        ShareLinksDone::Revoked(_, revoked) => serde_json::to_string_pretty(revoked),
    }
}

pub(crate) fn text(done: &ShareLinksDone, now_ms: u64) -> String {
    match done {
        ShareLinksDone::Listed(project, ShareLinkList { links }) if links.is_empty() => {
            format!(
                "{project} has no share links that have not run out. Make one with `weft share {project}`."
            )
        }
        ShareLinksDone::Listed(_, ShareLinkList { links }) => {
            links.iter().map(|link| line(link, now_ms)).collect::<Vec<_>>().join("\n")
        }
        ShareLinksDone::Revoked(project, ShareLinkRevoked { link, revoked_now: true }) => format!(
            "Revoked {} on {project}: routers refuse it from their next refresh, within seconds, in browsers that \
             already opened it too. The project's other links go on working.",
            link.id
        ),
        ShareLinksDone::Revoked(project, ShareLinkRevoked { link, .. }) => format!(
            "{} on {project} was already revoked by {}: nothing changed.",
            link.id,
            link.revoked_by.as_deref().unwrap_or("someone")
        ),
    }
}

/// `shl_…  feature/login  made by octocat 2h ago, runs out in 3 days; revoked by hubot 4m ago`.
fn line(link: &ShareLinkRecordView, now_ms: u64) -> String {
    let ago = |at: u64| crate::agents::ago(now_ms.saturating_sub(at) / 1000);
    let runs_out = match link.expires_at.saturating_sub(now_ms).div_ceil(86_400_000) {
        1 => "1 day".to_owned(),
        days => format!("{days} days"),
    };
    let made = format!("made by {} {}, runs out in {runs_out}", link.made_by, ago(link.made_at));
    match (&link.revoked_by, link.revoked_at) {
        (Some(by), Some(at)) => format!("{}  {}  {made}; revoked by {by} {}", link.id, link.branch, ago(at)),
        _ => format!("{}  {}  {made}", link.id, link.branch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400_000;

    fn link(revoked: Option<(&str, u64)>) -> ShareLinkRecordView {
        ShareLinkRecordView {
            id: "shl_1".to_owned(),
            branch: "feature/login".to_owned(),
            made_by: "octocat".to_owned(),
            made_at: DAY,
            expires_at: 4 * DAY,
            revoked_by: revoked.map(|(by, _)| by.to_owned()),
            revoked_at: revoked.map(|(_, at)| at),
        }
    }

    #[test]
    fn lists_each_link_with_who_made_it_and_who_revoked_it_never_the_link() {
        let listed = ShareLinksDone::Listed(
            "shop".to_owned(),
            ShareLinkList { links: vec![link(Some(("hubot", DAY + 3_600_000))), link(None)] },
        );
        assert_eq!(
            text(&listed, DAY + 7_200_000),
            "shl_1  feature/login  made by octocat 2h ago, runs out in 3 days; revoked by hubot 1h ago\n\
             shl_1  feature/login  made by octocat 2h ago, runs out in 3 days"
        );
        let none = ShareLinksDone::Listed("shop".to_owned(), ShareLinkList { links: Vec::new() });
        assert!(text(&none, DAY).starts_with("shop has no share links"), "{}", text(&none, DAY));
    }

    #[test]
    fn says_whether_this_revocation_stopped_the_link_or_one_before_it_had() {
        let revoked = |now| {
            ShareLinksDone::Revoked(
                "shop".to_owned(),
                ShareLinkRevoked { link: link(Some(("hubot", DAY))), revoked_now: now },
            )
        };
        assert!(text(&revoked(true), DAY).starts_with("Revoked shl_1 on shop: routers refuse it"));
        assert_eq!(
            text(&revoked(false), DAY),
            "shl_1 on shop was already revoked by hubot: nothing changed."
        );
    }
}
