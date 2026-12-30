//! The team's members, and what proves who is calling (decision 0013).

use std::time::Duration;

use crate::agent_token::{AgentScope, Reach};
use crate::app_key::AppKey;
use crate::client_access::{ClientGrant, Readable};
use crate::env::EnvTarget;
use crate::github::{GitHubAccount, GitHubLogin, GitHubUser};
use crate::ids::TeamId;
use crate::project::Project;
use crate::session::SESSION_LENGTH;
use crate::time::Timestamp;

/// How long a token `weft login` makes works for (decision 0066).
pub const PERSONAL_TOKEN_DAYS: u64 = 90;

/// The day a personal token made at `made` stops.
pub fn personal_token_expires(made: Timestamp) -> Timestamp {
    made.plus(std::time::Duration::from_secs(PERSONAL_TOKEN_DAYS * 24 * 3600))
}

/// Someone on the team: they may use the API, and open the team's previews. A person is their GitHub account's id;
/// the login is what they are shown and added by (decision 0219).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub login: GitHubLogin,
    /// GitHub's number for the account, once it has signed in: from then on nobody else is this member, whoever has
    /// the login. `None` for a login added before its first sign-in.
    pub github_id: Option<u64>,
    pub added_at: Timestamp,
}

impl Member {
    pub fn is(&self, account: &GitHubAccount) -> bool {
        account.is(self.github_id, &self.login)
    }
}

/// A person's place on a team: which, and the login they are listed there by, which the tokens they make in it are
/// kept under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    pub team: TeamId,
    pub login: GitHubLogin,
}

/// Someone asked onto a team, where anyone may sign up: a member once they say yes, and nothing on the team, nor in what
/// they sign in to, until then (decision 0219).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub team: TeamId,
    pub login: GitHubLogin,
    /// Whose it is, as a member's `github_id` says it.
    pub github_id: Option<u64>,
    /// Who asked them, as the activity log names them.
    pub by: String,
    pub at: Timestamp,
}

impl Invitation {
    pub fn is_for(&self, account: &GitHubAccount) -> bool {
        account.is(self.github_id, &self.login)
    }
}

/// How long GitHub's word on someone's organisations and teams counts (decision 0072): a preview grant runs out
/// this long after GitHub said it, and the control plane signs none from a session that heard it longer ago,
/// sending the browser through GitHub again first. Someone removed from an organisation is let in no more once
/// this has passed (`specs/tla/MembershipRefresh.tla`).
pub const REFRESH_WINDOW: Duration = Duration::from_secs(60 * 60);

/// A browser signed in to the control plane: who GitHub said they were, and until when (12 hours, as a
/// preview session).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    pub user: GitHubUser,
    pub until: Timestamp,
}

impl SignedIn {
    /// When GitHub said who they are, with their organisations and teams. A session is never extended (a
    /// refresh signs in again, which starts another), so this is one session's length before it ends.
    pub fn read_at(&self) -> Timestamp {
        self.until.minus(SESSION_LENGTH)
    }

    /// When what GitHub said stops counting: a refresh window after it was said, or the session's end if sooner.
    /// A preview grant signed from this session runs out then.
    pub fn refresh_by(&self) -> Timestamp {
        self.read_at().plus(REFRESH_WINDOW).min(self.until)
    }

    /// Whether what GitHub said still counts at `now`; if not, the person goes through GitHub again.
    pub fn fresh(&self, now: Timestamp) -> bool {
        now < self.refresh_by()
    }
}

/// An API token as kept: its digest, never the token. A personal one (`weft login`) acts for its login while
/// that login is a member; an agent's (decision 0030) acts for whoever made it, within its scope. Either stops on
/// the day it runs out (decision 0066).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiToken {
    /// Names the token for listing and revoking: `tok_...`.
    pub id: String,
    /// The team it acts for: every request made with it is that team's (decision 0041).
    pub team: TeamId,
    pub digest: String,
    /// Whose it is: a member's, or `None` for an agent token made with the operator's token.
    pub login: Option<GitHubLogin>,
    pub created_at: Timestamp,
    /// The moment it stops working.
    pub expires_at: Timestamp,
    /// What makes it an agent's; a personal token has none.
    pub agent: Option<AgentGrant>,
    /// The MCP client a member's token was given to, and what it was let do (decisions 0161 and 0241): whoever holds it is a
    /// program, whatever it may do of what the member can. None for `weft login`'s and for one kept before this was.
    pub client: Option<ClientGrant>,
}

impl ApiToken {
    /// Whether it still works at `now`: it stops at the moment it runs out.
    pub fn works_at(&self, now: Timestamp) -> bool {
        now < self.expires_at
    }
}

/// What makes a token an agent's: its name and what it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentGrant {
    pub name: String,
    pub scope: AgentScope,
}

/// The program a member's request came through: an MCP client they let in, which acts as them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Through {
    /// What the client called itself as it registered: its own claim, so it is only ever shown quoted.
    pub client: String,
    /// The id of the token it holds, `tok_...`, never the token: revoking it stops this program alone.
    pub token_id: String,
}

/// As the activity log writes it after the member's login: `"Claude Code" (tok_12)`, with whatever could close the quotes or
/// turn the line around escaped.
impl std::fmt::Display for Through {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} ({})", self.client, self.token_id)
    }
}

/// Who an API request comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// The operator's own token (`WEFT_TOKEN`).
    Operator,
    Member(GitHubLogin),
    /// An agent token: which one, whose (`None`: the operator's), and what it reaches.
    Agent {
        id: String,
        name: String,
        of: Option<GitHubLogin>,
        scope: AgentScope,
    },
    /// An MCP client a member let in to read alone (decision 0241): its token's id, the name it gave itself, who let it
    /// in, and what of their team it reads. It is never its member: what a member may do, it may not.
    Reader {
        id: String,
        client: String,
        of: GitHubLogin,
        reads: Readable,
    },
    /// An app's own key (`WEFT_TOKEN`, decision 0057): its team, project and environment.
    App(AppKey),
    /// Whoever looks around Weft's demo team (decision 2431): nobody in particular. It is answered from samples where the
    /// caller is found out, and never goes on to anything of a team's, so each rule here gives it nothing.
    Demo,
}

impl Caller {
    /// What it reaches of a project it may act on: everything, but for an agent token and an app's key held to
    /// previews.
    pub fn reach(&self) -> Reach {
        match self {
            Self::Operator | Self::Member(_) => Reach::Production,
            Self::Agent { scope, .. } => scope.reach,
            Self::App(key) if key.environment == EnvTarget::Production => Reach::Production,
            Self::Reader { .. } | Self::App(_) | Self::Demo => Reach::Previews,
        }
    }

    /// Whether it may know of `project`, one of its team's: an agent token and an app's key know their own alone, and an
    /// MCP client those its person chose.
    pub fn sees(&self, project: &Project) -> bool {
        match self {
            Self::Operator | Self::Member(_) => true,
            Self::Agent { scope, .. } => scope.project == project.name,
            Self::Reader { reads, .. } => reads.reaches(&project.id),
            Self::App(key) => key.project == project.name,
            Self::Demo => false,
        }
    }

    /// Who it is, across every team they act for: the operator, a member, one agent or client's token, or one environment's app.
    /// What is one team's is kept by the team too (`IdempotencyScope`).
    pub fn identity(&self) -> String {
        match self {
            Self::Operator => "operator".to_owned(),
            Self::Member(login) => format!("member:{login}"),
            Self::Agent { id, .. } => format!("agent:{id}"),
            Self::Reader { id, .. } => format!("reader:{id}"),
            // Its team too: two teams may each have a project of the same name.
            Self::App(key) => format!("app:{}:{}:{}", key.team, key.project, key.environment.as_str()),
            Self::Demo => "demo".to_owned(),
        }
    }

    /// How the activity log names who made a change: a login, the operator's token, an agent token and whose it
    /// is, or a project's app.
    pub fn named(&self) -> String {
        match self {
            Self::Operator => "the operator's token".to_owned(),
            Self::Member(login) => login.to_string(),
            Self::Agent { id, name, of: Some(login), .. } => format!("agent token {name} ({id}) of {login}"),
            Self::Agent { id, name, of: None, .. } => format!("agent token {name} ({id}) of the operator"),
            Self::Reader { id, client, of, .. } => format!("{client:?} ({id}), which only reads for {of}"),
            Self::App(key) => format!("{}'s app ({})", key.project, key.environment.as_str()),
            Self::Demo => "somebody in Weft's demo".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::EnvTarget;
    use crate::names::ProjectSlug;

    /// The name is the client's own claim: one made to read as somebody else's token, or as the end of the line, does not.
    #[test]
    fn a_clients_name_cannot_pass_for_more_than_a_name() {
        let through = |client: &str| Through { client: client.to_owned(), token_id: "tok_7".to_owned() };
        assert_eq!(through("Claude Code").to_string(), "\"Claude Code\" (tok_7)");
        assert_eq!(through("x\" (tok_1) of bob").to_string(), "\"x\\\" (tok_1) of bob\" (tok_7)");
        assert_eq!(
            through("a\u{202e}b").to_string(),
            "\"a\\u{202e}b\" (tok_7)",
            "no turning the line around"
        );
    }

    fn app(team: &str, project: &str, environment: EnvTarget) -> Caller {
        let (team, project) = (TeamId::parse(team).unwrap(), ProjectSlug::parse(project).unwrap());
        Caller::App(AppKey { team, project, environment, generation: 0 })
    }

    fn signed_in_at(at: Timestamp) -> SignedIn {
        let user = GitHubUser {
            id: 1,
            login: GitHubLogin::parse("monalisa").unwrap(),
            name: None,
            orgs: ["acme".to_owned()].into(),
            teams: std::collections::BTreeSet::new(),
            admin_of: std::collections::BTreeSet::new(),
            created_at: None,
        };
        SignedIn { user, until: at.plus(SESSION_LENGTH) }
    }

    #[test]
    fn what_github_said_counts_for_an_hour_of_a_twelve_hour_session() {
        let at = Timestamp::from_millis(1_000_000);
        let session = signed_in_at(at);
        assert_eq!(session.read_at(), at);
        assert_eq!(session.refresh_by(), at.plus(REFRESH_WINDOW));
        assert!(session.fresh(at));
        assert!(session.fresh(at.plus(REFRESH_WINDOW).minus(Duration::from_millis(1))));
        assert!(!session.fresh(at.plus(REFRESH_WINDOW)), "an hour on, GitHub is asked again");
        assert!(!session.fresh(at.plus(SESSION_LENGTH)));
    }

    #[test]
    fn keeps_apps_idempotency_keys_apart_by_team_project_and_environment() {
        let shop = app("team_a", "shop", EnvTarget::Production).identity();
        assert_ne!(shop, app("team_b", "shop", EnvTarget::Production).identity(), "another team's shop");
        assert_ne!(shop, app("team_a", "blog", EnvTarget::Production).identity());
        assert_ne!(shop, app("team_a", "shop", EnvTarget::Preview).identity());
        assert_eq!(app("team_a", "shop", EnvTarget::Preview).named(), "shop's app (preview)");
    }
}
