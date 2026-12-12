//! `weft access`: who may open a project's previews, and whether production asks for sign-in too
//! (decision 0019).

use weft_contracts::{
    AccessView, ApiError, ChangeAccess, CreateShareLink, ProtectProduction, SetPrivate, ShareLinkView,
};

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
        AccessCommand::Private { project, private } => {
            client.put(&path(&project, "/private"), &SetPrivate { private })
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
    client.post(&path, &CreateShareLink { branch, days }).map(|link| Done::Shared(project.to_owned(), link))
}

/// The link, how long it lasts, and the commands that stop it.
pub(crate) fn shared(project: &str, link: &ShareLinkView, now_ms: u64) -> String {
    // Read a moment after it was made, so the day it was made counts.
    let days = match link.expires_at.saturating_sub(now_ms).div_ceil(86_400_000) {
        1 => "1 day".to_owned(),
        days => format!("{days} days"),
    };
    // A control plane from before links had ids names none (decision 0186).
    let stop = if link.id.is_empty() {
        "Stop every link at once".to_owned()
    } else {
        format!(
            "Revoke it alone with `weft share-links revoke {project} {}`; stop every link at once",
            link.id
        )
    };
    format!(
        "{}\nAnyone with this link can open the preview for {days}. {stop} with `weft access deny {project} \
         share-links`.",
        link.url
    )
}

/// The policy, as people name who it lets in. A private project lets no visitor in, so what it would let in once
/// public again comes after that.
pub(crate) fn shown(view: &AccessView) -> String {
    let mut lines = Vec::new();
    let indent = if view.private {
        lines.push(format!(
            "{0} is private: visitors are answered 404, and only the projects in its networks reach it, at \
             http://{0}.internal.",
            view.project
        ));
        lines.push(format!("Once public again (`weft access private {} off`):", view.project));
        "  "
    } else {
        ""
    };
    lines.push(format!("{indent}{}'s previews are open to:", view.project));
    if view.allowed.is_empty() {
        lines.push(format!("{indent}  nobody but bypass tokens: let someone in with `weft access allow`"));
    }
    lines.extend(view.allowed.iter().map(|who| format!("{indent}  {who}")));
    lines.push(if view.protect_production {
        format!("{indent}Production asks for sign-in too, and lets in the same people.")
    } else {
        format!("{indent}Production is public.")
    });
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_many_days_a_share_link_lasts_counting_the_day_it_was_made() {
        let day = 86_400_000;
        let link =
            |expires_at| ShareLinkView { url: "https://x".to_owned(), expires_at, id: "shl_1".to_owned() };
        // Read a moment after it was made, a one-day link still lasts a day.
        assert!(shared("shop", &link(1_000 + day), 1_050).contains("for 1 day."));
        assert!(shared("shop", &link(1_000 + 7 * day), 1_050).contains("for 7 days."));
    }

    #[test]
    fn names_the_project_and_the_id_a_share_link_is_revoked_by_when_the_control_plane_kept_one() {
        let link = |id: &str| ShareLinkView {
            url: "https://x".to_owned(),
            expires_at: 86_400_000,
            id: id.to_owned(),
        };
        let named = shared("shop", &link("shl_1"), 0);
        assert!(named.contains("Revoke it alone with `weft share-links revoke shop shl_1`;"), "{named}");
        let before = shared("shop", &link(""), 0);
        assert!(
            before.ends_with("for 1 day. Stop every link at once with `weft access deny shop share-links`.")
        );
    }

    #[test]
    fn says_a_private_project_lets_no_visitor_in_before_what_it_would_once_public() {
        let view = |private| AccessView {
            project: "api".to_owned(),
            allowed: vec!["team-members".to_owned()],
            protect_production: false,
            private,
        };
        assert_eq!(shown(&view(false)), "api's previews are open to:\n  team-members\nProduction is public.");
        let private = shown(&view(true));
        assert!(private.starts_with("api is private: visitors are answered 404"), "{private}");
        assert!(
            private.ends_with("\n  api's previews are open to:\n    team-members\n  Production is public."),
            "{private}"
        );
    }
}
