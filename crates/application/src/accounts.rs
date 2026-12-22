//! Members, sign-in sessions and personal API tokens (decision 0013; agents' tokens are `agent_tokens`): anyone may prove who they are with
//! GitHub; only the team's members act. Sessions and tokens are random, and kept as digests.

use weft_domain::oauth::McpClient;
use weft_domain::{
    ApiToken, Caller, GitHubLogin, GitHubUser, LoginError, Member, SESSION_LENGTH, SignedIn, TeamId,
    Timestamp, TokenError, TooNew, old_enough, personal_token_expires,
};
use weft_ports::{AccountStore, AccountStoreError, Clock, Ids, Tokens};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    #[error("{0}")]
    InvalidLogin(#[from] LoginError),
    #[error("{0} is not a member of this team: a member can add them with `weft members add {0}`")]
    NotAMember(GitHubLogin),
    #[error("{0}")]
    Token(#[from] TokenError),
    #[error("an agent token cannot make tokens: a person's token or the operator's can")]
    AgentsCannotMakeTokens,
    #[error("an app's key (WEFT_TOKEN) cannot make tokens: a person's token or the operator's can")]
    AppsCannotMakeTokens,
    /// On no team, and their GitHub account too new for a team of their own (decision 0088).
    #[error("{0}")]
    TooNew(#[from] TooNew),
    #[error("accounts are unavailable right now: {0}")]
    Unavailable(String),
}

impl From<AccountStoreError> for AccountError {
    fn from(error: AccountStoreError) -> Self {
        match error {
            AccountStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// Who a browser's session is on the API (decision 0042).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionCaller {
    /// Not signed in: the session is unknown, has run out, or was signed out.
    SignedOut,
    /// Signed in with GitHub as someone who is on no team yet.
    OnNoTeam(GitHubLogin),
    /// Signed in with GitHub as someone on no team, whose account is too new for a team of their own.
    TooNew(TooNew),
    /// A member, acting for this team.
    Member(TeamId, Caller),
}

/// A personal token `weft login` takes back, or an MCP client, shown this once, and the moment it stops.
#[derive(Clone, PartialEq, Eq)]
pub struct Issued {
    /// Names it for listing and revoking: `tok_...`.
    pub id: String,
    pub token: String,
    pub expires_at: Timestamp,
}

/// Which it is and when it stops, and never the token itself.
impl std::fmt::Debug for Issued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Issued")
            .field("id", &self.id)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// The ports these use cases need.
#[derive(Debug)]
pub struct Accounts<'a, S, T: ?Sized, C: ?Sized, I: ?Sized> {
    pub store: &'a S,
    pub tokens: &'a T,
    pub clock: &'a C,
    pub ids: &'a I,
    /// Whether someone signed in with GitHub and on no team gets a team of their own (decision 0041,
    /// `WEFT_OPEN_SIGN_UP`); otherwise only people a member adds act.
    pub open_sign_up: bool,
    /// Open to sign-up, how many days old a GitHub account must be for a team of its own
    /// (`WEFT_SIGN_UP_MIN_ACCOUNT_DAYS`, decision 0088); any, when `None`.
    pub min_account_days: Option<u32>,
}

impl<S: AccountStore, T: Tokens + ?Sized, C: Clock + ?Sized, I: Ids + ?Sized> Accounts<'_, S, T, C, I> {
    /// Adds a member by GitHub login, and says whether they were new to the team.
    pub async fn add_member(&self, team: &TeamId, login: &str) -> Result<(GitHubLogin, bool), AccountError> {
        let login = GitHubLogin::parse(login)?;
        let added =
            self.store.add_member(team, Member { login: login.clone(), added_at: self.clock.now() }).await?;
        Ok((login, added))
    }

    /// Removes a member; their sessions and tokens stop working on their next request.
    pub async fn remove_member(
        &self,
        team: &TeamId,
        login: &str,
    ) -> Result<(GitHubLogin, bool), AccountError> {
        let login = GitHubLogin::parse(login)?;
        let removed = self.store.remove_member(team, &login).await?;
        Ok((login, removed))
    }

    pub async fn members(&self, team: &TeamId) -> Result<Vec<Member>, AccountError> {
        Ok(self.store.members(team).await?)
    }

    /// The teams `login` is a member of, the one they joined first first.
    pub async fn teams_of(&self, login: &GitHubLogin) -> Result<Vec<TeamId>, AccountError> {
        Ok(self.store.teams_of(login).await?)
    }

    /// The team someone signed in with GitHub acts for: the first they joined. Open to sign-up, someone on no team
    /// is made the first member of a team of their own, named for their login, so requests that ask at once add
    /// them to the same team, and someone removed from every team gets theirs on their next request
    /// (`specs/tla/SignUp.tla`). Closed, someone on no team acts for none. A team of one's own may need a GitHub
    /// account so many days old, made at `made` as GitHub said: someone younger is refused with how long to wait.
    pub async fn team_of(
        &self,
        login: &GitHubLogin,
        made: Option<Timestamp>,
    ) -> Result<Option<TeamId>, AccountError> {
        if let Some(team) = self.store.teams_of(login).await?.into_iter().next() {
            return Ok(Some(team));
        }
        if !self.open_sign_up {
            return Ok(None);
        }
        old_enough(login, made, self.min_account_days, self.clock.now())?;
        let own = TeamId::own(login);
        self.store.add_member(&own, Member { login: login.clone(), added_at: self.clock.now() }).await?;
        Ok(Some(own))
    }

    pub async fn is_member(&self, team: &TeamId, login: &GitHubLogin) -> Result<bool, AccountError> {
        Ok(self.store.members(team).await?.iter().any(|m| m.login == *login))
    }

    /// Starts a browser session for someone GitHub vouched for; the token goes in their cookie.
    pub async fn sign_in(&self, user: GitHubUser) -> Result<String, AccountError> {
        let token = self.tokens.issue();
        let signed_in = SignedIn { user, until: self.clock.now().plus(SESSION_LENGTH) };
        self.store.start_session(&self.tokens.digest(&token), signed_in).await?;
        Ok(token)
    }

    /// Who a session cookie belongs to, unless it is unknown or has run out.
    pub async fn signed_in(&self, token: &str) -> Result<Option<SignedIn>, AccountError> {
        let found = self.store.session(&self.tokens.digest(token)).await?;
        Ok(found.filter(|session| self.clock.now() < session.until))
    }

    /// Who a browser's session acts as on the API (decision 0042): the member it names, for the team they joined
    /// first, as `weft login`'s token does; or why it acts for nobody (on no team, too new for a team of their own,
    /// or the session is over).
    pub async fn session_caller(&self, token: &str) -> Result<SessionCaller, AccountError> {
        let Some(session) = self.signed_in(token).await? else { return Ok(SessionCaller::SignedOut) };
        let login = session.user.login;
        Ok(match self.team_of(&login, session.user.created_at).await {
            Ok(Some(team)) => SessionCaller::Member(team, Caller::Member(login)),
            Ok(None) => SessionCaller::OnNoTeam(login),
            Err(AccountError::TooNew(too_new)) => SessionCaller::TooNew(too_new),
            Err(error) => return Err(error),
        })
    }

    /// Signs a browser out: its session stops working at once, wherever its cookie is kept.
    pub async fn sign_out(&self, token: &str) -> Result<(), AccountError> {
        Ok(self.store.end_session(&self.tokens.digest(token)).await?)
    }

    /// A personal API token for a member, shown once, and the moment it stops (decision 0066).
    pub async fn issue_token(&self, team: &TeamId, login: &GitHubLogin) -> Result<Issued, AccountError> {
        self.issue(team, login, None).await
    }

    /// The same for an MCP client a member let in (decision 0161): kept with what the client calls itself, so the list of
    /// tokens and the activity log tell it from the member.
    pub async fn issue_client_token(
        &self,
        team: &TeamId,
        login: &GitHubLogin,
        client: &McpClient,
    ) -> Result<Issued, AccountError> {
        self.issue(team, login, Some(client.name.clone())).await
    }

    async fn issue(
        &self,
        team: &TeamId,
        login: &GitHubLogin,
        client: Option<String>,
    ) -> Result<Issued, AccountError> {
        if !self.is_member(team, login).await? {
            return Err(AccountError::NotAMember(login.clone()));
        }
        let token = self.tokens.issue();
        let id = self.ids.next("tok");
        let now = self.clock.now();
        let expires_at = personal_token_expires(now);
        let kept = ApiToken {
            id: id.clone(),
            team: team.clone(),
            digest: self.tokens.digest(&token),
            login: Some(login.clone()),
            created_at: now,
            expires_at,
            agent: None,
            client,
        };
        self.store.add_token(kept).await?;
        Ok(Issued { id, token, expires_at })
    }
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
