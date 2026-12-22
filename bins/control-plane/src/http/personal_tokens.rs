//! Making a person's own token: `weft login`'s, and one for an MCP client they let in (decision 0161). Neither is an
//! operation of the contract, so the layer that writes every change down never sees them: each is written in the
//! activity log here, with the token's id, and the client by the name it gave itself (decision 0190).

use weft_application::{AccountError, Issued};
use weft_domain::oauth::{McpClient, Redirect};
use weft_domain::{ClientAccess, GitHubAccount, PERSONAL_TOKEN_DAYS, ProjectId, Readable, TeamId};

use crate::audit;
use crate::state::{AppState, Stores};

/// The token `weft login` takes back.
pub(super) async fn for_the_cli<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    account: &GitHubAccount,
) -> Result<Issued, AccountError> {
    let issued = state.accounts().issue_token(team, account).await?;
    write(state, team, account, &issued, "signed in with `weft login`").await;
    Ok(issued)
}

/// A client a member let in, as its code says: who it is, where the code went, and what it may do.
#[derive(Debug, Clone, Copy)]
pub(super) struct LetIn<'a> {
    pub(super) client: &'a McpClient,
    pub(super) redirect: &'a Redirect,
    pub(super) access: &'a ClientAccess,
}

impl LetIn<'_> {
    /// As the activity log says it. The name is the client's own claim, so it is quoted and escaped, and the site its code
    /// went to is said beside it, which is not.
    fn written(&self) -> String {
        let at = self.redirect.site().map(|site| format!(" at {site}")).unwrap_or_default();
        let may = match self.access {
            ClientAccess::Full => "act for them".to_owned(),
            ClientAccess::Read(Readable::Every) => {
                "read every project of theirs, and nothing else".to_owned()
            }
            ClientAccess::Read(Readable::These(chosen)) => {
                let ids: Vec<&str> = chosen.iter().map(ProjectId::as_str).collect();
                format!("read {}, and nothing else", ids.join(", "))
            }
        };
        format!("let an MCP client calling itself {:?}{at} {may}", self.client.name)
    }
}

/// The token of a client its member let in on the control plane's own page.
pub(super) async fn for_a_client<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    account: &GitHubAccount,
    let_in: LetIn<'_>,
) -> Result<Issued, AccountError> {
    let issued =
        state.accounts().issue_client_token(team, account, let_in.client, let_in.access.clone()).await?;
    write(state, team, account, &issued, &let_in.written()).await;
    Ok(issued)
}

async fn write<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    account: &GitHubAccount,
    issued: &Issued,
    how: &str,
) {
    let what = format!("{how}: token {} works for {PERSONAL_TOKEN_DAYS} days", issued.id);
    audit::on_a_page(state, team, account.login(), what).await;
}
