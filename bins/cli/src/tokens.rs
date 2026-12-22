//! `weft tokens`: tokens for agents, each reaching one project's previews or its production too, for some days
//! (decision 0030). The token is printed once, when it is made.

use clap::Subcommand;
use weft_contracts::{ApiError, CreateToken, TokenCreated, TokenRevoked, TokenView, WhoAmI};

use crate::client::{Client, segment};
use crate::done::Done;
use crate::now_millis;

#[derive(Debug, Subcommand)]
pub enum TokensCommand {
    /// Make a token for an agent that reaches one project's previews, or its production too, for some days; shown once
    Create {
        /// What the agent is called, such as claude
        #[arg(long)]
        name: String,
        /// The one project it reaches
        #[arg(long)]
        project: String,
        /// previews or production [default: previews]
        #[arg(long)]
        reach: Option<String>,
        /// How many days it works for [default: 30, at most 365]
        #[arg(long)]
        days: Option<String>,
    },
    /// List the team's tokens: whose each is, what it reaches and when it stops, never the token
    List,
    /// Stop a token on its next request
    Revoke {
        /// The token's id, from `weft tokens list`
        id: String,
    },
}

pub(crate) fn execute(client: &Client, command: TokensCommand) -> Result<Done, ApiError> {
    match command {
        TokensCommand::Create { name, project, reach, days } => {
            let create = CreateToken { name, project, reach, days };
            client.post("/v1/tokens", &create).map(|created| Done::TokenCreated(created, now_millis()))
        }
        TokensCommand::List => client.get("/v1/tokens").map(|list| Done::Tokens(list, now_millis())),
        TokensCommand::Revoke { id } => {
            client.delete(&format!("/v1/tokens/{}", segment(&id))).map(Done::TokenRevoked)
        }
    }
}

pub(crate) fn created(created: &TokenCreated, now: u64) -> String {
    let view = &created.view;
    format!(
        "Made {} ({}): it reaches {}, {}.\nGive it to the agent as WEFT_TOKEN. It is shown this once:\n\n  {}",
        view.name.as_deref().unwrap_or("a token"),
        view.id,
        reaches(view),
        stops(view, now),
        created.token
    )
}

pub(crate) fn listed(tokens: &[TokenView], now: u64) -> String {
    if tokens.is_empty() {
        return "No tokens yet. Make one for an agent with `weft tokens create --name <name> --project <project>`."
            .to_owned();
    }
    let rows: Vec<[String; 5]> = tokens
        .iter()
        .map(|t| {
            // A client's name is its own claim, so it is quoted: no agent's token can be passed for with one.
            let client = t.client.as_ref().map(|client| format!("{client:?} (MCP client)"));
            let name = t.name.clone().or(client).unwrap_or_else(|| "(weft login)".to_owned());
            let whose = t.owner.clone().unwrap_or_else(|| "the operator".to_owned());
            [t.id.clone(), name, reaches(t), whose, stops(t, now)]
        })
        .collect();
    let header = ["ID", "NAME", "REACHES", "WHOSE", "STOPS"].map(str::to_owned);
    let width =
        |i: usize| rows.iter().chain([&header]).map(|r| r.get(i).map_or(0, String::len)).max().unwrap_or(0);
    let widths = [width(0), width(1), width(2), width(3)];
    std::iter::once(&header)
        .chain(&rows)
        .map(|[id, name, reach, whose, stop]| {
            let [a, b, c, d] = widths;
            format!("{id:a$}  {name:b$}  {reach:c$}  {whose:d$}  {stop}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn revoked(revoked: &TokenRevoked) -> String {
    if revoked.revoked {
        format!("Revoked {}: it stops on its next request.", revoked.id)
    } else {
        format!("There is no token {}: nothing changed.", revoked.id)
    }
}

/// `weft whoami` for an agent token.
pub(crate) fn agent(who: &WhoAmI, view: &TokenView, now: u64) -> String {
    let whose = who.login.as_deref().unwrap_or("the operator");
    let name = view.name.as_deref().unwrap_or("a token");
    format!("agent token {name} ({}) of {whose}: it reaches {}, {}", view.id, reaches(view), stops(view, now))
}

/// `previews of shop`, `shop, production included`, or everything for a person's own token.
fn reaches(view: &TokenView) -> String {
    match (view.project.as_deref(), view.reach.as_deref()) {
        (Some(project), Some("production")) => format!("{project}, production included"),
        (Some(project), _) => format!("previews of {project}"),
        _ => "everything its person may do".to_owned(),
    }
}

fn stops(view: &TokenView, now: u64) -> String {
    match view.expires_at {
        Some(at) if at <= now => "stopped".to_owned(),
        Some(at) => match (at - now).div_ceil(86_400_000) {
            1 => "for 1 more day".to_owned(),
            days => format!("for {days} more days"),
        },
        None => "while its person is a member".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An MCP client's name is its own claim: one that calls itself what an agent's token or `weft login` is listed as is
    /// still told apart from both.
    #[test]
    fn lists_a_clients_token_by_the_name_it_gave_itself_quoted() {
        let held_by = |client: Option<&str>| TokenView {
            id: "tok_1".to_owned(),
            name: None,
            owner: Some("octocat".to_owned()),
            project: None,
            reach: None,
            created_at: 0,
            expires_at: Some(86_400_000),
            client: client.map(str::to_owned),
        };
        let listed = listed(&[held_by(Some("Claude Code")), held_by(Some("(weft login)")), held_by(None)], 0);
        let names: Vec<&str> = listed.lines().skip(1).filter_map(|line| line.split("  ").nth(1)).collect();
        assert_eq!(names, ["\"Claude Code\" (MCP client)", "\"(weft login)\" (MCP client)", "(weft login)"]);
    }
}
