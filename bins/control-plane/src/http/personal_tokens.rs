//! Making a person's own token: `weft login`'s, and one for an MCP client they let in (decision 0161). Neither is an
//! operation of the contract, so the layer that writes every change down never sees them: each is written in the
//! activity log here, with the token's id, and the client by the name it gave itself (decision 0190).

use weft_application::{AccountError, Issued};
use weft_domain::oauth::McpClient;
use weft_domain::{Activity, GitHubAccount, PERSONAL_TOKEN_DAYS, TeamId};
use weft_ports::ActivityStore;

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

/// The token of `client`, which its member allowed on the control plane's own page.
pub(super) async fn for_a_client<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    account: &GitHubAccount,
    client: &McpClient,
) -> Result<Issued, AccountError> {
    let issued = state.accounts().issue_client_token(team, account, client).await?;
    // Quoted and escaped: the name is the client's own claim.
    write(
        state,
        team,
        account,
        &issued,
        &format!("let an MCP client calling itself {:?} act for them", client.name),
    )
    .await;
    Ok(issued)
}

/// As the rest of the trail: one that cannot be written is logged, and the sign-in stands.
async fn write<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    account: &GitHubAccount,
    issued: &Issued,
    how: &str,
) {
    let entry = Activity {
        team: team.clone(),
        at: state.clock.now(),
        by: account.login().to_string(),
        what: format!("{how}: token {} works for {PERSONAL_TOKEN_DAYS} days", issued.id),
        why: String::new(),
        done: true,
    };
    if let Err(error) = state.activity.record(entry).await {
        eprintln!("audit trail: {error}");
    }
}
