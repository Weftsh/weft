//! `weft access`: who may open a project's previews, and whether production asks for sign-in too
//! (decision 0019).

use weft_contracts::{AccessView, ApiError, ChangeAccess, CreateShareLink, ProtectProduction, ShareLinkView};

use crate::Done;
use crate::args::AccessCommand;
use crate::client::{Client, segment};

pub(crate) fn execute(client: &Client, command: AccessCommand) -> Result<Done, ApiError> {
    let path = |project: &str, rest: &str| format!("/v1/projects/{}/access{rest}", segment(project));
    match command {
        AccessCommand::Show { project } => client.get(&path(&project, "")),
        AccessCommand::Allow { project, who } => {
            client.post(&path(&project, "/allow"), &ChangeAccess { who })
        }
        AccessCommand::Deny { project, who } => client.post(&path(&project, "/deny"), &ChangeAccess { who }),
        AccessCommand::ProtectProduction { project, protect } => {
            client.put(&path(&project, "/production"), &ProtectProduction { protect })
        }
    }
    .map(Done::Access)
}

/// `weft share`: a link to a branch's preview for someone without GitHub.
pub(crate) fn share(
    client: &Client,
    project: &str,
    branch: Option<String>,
    days: Option<String>,
) -> Result<Done, ApiError> {
    let path = format!("/v1/projects/{}/share", segment(project));
    client.post(&path, &CreateShareLink { branch, days }).map(Done::Shared)
}

/// The link, and how long it lasts.
pub(crate) fn shared(link: &ShareLinkView, now_ms: u64) -> String {
    // Read a moment after it was made, so the day it was made counts.
    let days = match link.expires_at.saturating_sub(now_ms).div_ceil(86_400_000) {
        1 => "1 day".to_owned(),
        days => format!("{days} days"),
    };
    format!(
        "{}\nAnyone with this link can open the preview for {days}. Stop every link at once with \
         `weft access deny <project> share-links`.",
        link.url
    )
}

/// The policy, as people name who it lets in.
pub(crate) fn shown(view: &AccessView) -> String {
    let mut lines = vec![format!("{}'s previews are open to:", view.project)];
    if view.allowed.is_empty() {
        lines.push("  nobody but bypass tokens: let someone in with `weft access allow`".to_owned());
    }
    lines.extend(view.allowed.iter().map(|who| format!("  {who}")));
    lines.push(if view.protect_production {
        "Production asks for sign-in too, and lets in the same people.".to_owned()
    } else {
        "Production is public.".to_owned()
    });
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_many_days_a_share_link_lasts_counting_the_day_it_was_made() {
        let day = 86_400_000;
        let link = |expires_at| ShareLinkView { url: "https://x".to_owned(), expires_at };
        // Read a moment after it was made, a one-day link still lasts a day.
        assert!(shared(&link(1_000 + day), 1_050).contains("for 1 day."));
        assert!(shared(&link(1_000 + 7 * day), 1_050).contains("for 7 days."));
    }
}
