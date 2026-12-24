//! Members, sign-in sessions and personal API tokens (decision 0013; agents' tokens are `agent_tokens`, and asking
//! someone onto a team `invitations`): anyone may prove who they are with GitHub; only the team's members act. Sessions
//! and tokens are random, and kept as digests.

use weft_domain::oauth::McpClient;
use weft_domain::{
    ApiToken, Caller, ClientAccess, ClientGrant, GitHubAccount, GitHubLogin, GitHubUser, Invitation,
    LoginError, Member, Membership, ProjectId, SESSION_LENGTH, SignedIn, TeamId, Timestamp, TokenError,
    TooNew, personal_token_expires,
};
use weft_ports::{AccountStoreError, Clock, Ids, InvitationStore, Removal, Tokens};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    #[error("{0}")]
    InvalidLogin(#[from] LoginError),
    #[error("{0} is not a member of this team: a member can add them with `weft members add {0}`")]
    NotAMember(GitHubLogin),
    /// Nobody could act for the team again, nor add anyone to it.
    #[error("{0} is the only member of this team: add somebody else before removing them")]
    LastMember(GitHubLogin),
    #[error("{0}")]
    Token(#[from] TokenError),
    #[error("an agent token cannot make tokens: a person's token or the operator's can")]
    AgentsCannotMakeTokens,
    #[error("an app's key (WEFT_TOKEN) cannot make tokens: a person's token or the operator's can")]
    AppsCannotMakeTokens,
    /// On no team, and their GitHub account too new for a team of their own (decision 0088).
    #[error("{0}")]
    TooNew(#[from] TooNew),
    /// On no team, and asked onto one: they say which it is to be, on a page, before anything is anybody's.
    #[error(
        "{} asked {} onto their team: join it, or start a team of your own, at {path} on this control plane",
        .0.by, .0.login, path = JOIN_PATH
    )]
    Invited(Invitation),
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

/// The page where someone says yes to a team that asked them, or starts one of their own.
pub const JOIN_PATH: &str = "/v1/auth/join";

/// Who a browser's session is on the API (decision 0042).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionCaller {
    /// Not signed in: the session is unknown, has run out, or was signed out.
    SignedOut,
    /// Signed in with GitHub as someone who is on no team yet.
    OnNoTeam(GitHubLogin),
    /// Signed in with GitHub as someone on no team, whose account is too new for a team of their own.
    TooNew(TooNew),
    /// Signed in with GitHub as someone on no team, whom one has asked.
    Invited(Invitation),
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

impl<S: InvitationStore, T: Tokens + ?Sized, C: Clock + ?Sized, I: Ids + ?Sized> Accounts<'_, S, T, C, I> {
    /// Adds a member by GitHub login, and says whether they were new to the team: only where being added is being a
    /// member (`add_or_invite`).
    pub async fn add_member(&self, team: &TeamId, login: &str) -> Result<(GitHubLogin, bool), AccountError> {
        let login = GitHubLogin::parse(login)?;
        // The store knows whose login it is where they are signed in now; otherwise their first sign-in says.
        let member = Member { login: login.clone(), github_id: None, added_at: self.clock.now() };
        let added = self.store.add_member(team, member).await?;
        Ok((login, added))
    }

    /// Removes a member: their sessions stop acting for the team on their next request, and their tokens for it are
    /// forgotten, so being added again later brings none back. Not the last of a team sign-up made: only the first
    /// team has the operator's token to add someone with.
    pub async fn remove_member(
        &self,
        team: &TeamId,
        login: &str,
    ) -> Result<(GitHubLogin, bool), AccountError> {
        let login = GitHubLogin::parse(login)?;
        if !self.open_sign_up || *team == TeamId::first() {
            let removed = self.store.remove_member(team, &login).await?;
            return Ok((login, removed));
        }
        match self.store.remove_unless_last(team, &login).await? {
            Removal::Done => Ok((login, true)),
            Removal::NotThere => Ok((login, false)),
            Removal::Last => Err(AccountError::LastMember(login)),
        }
    }

    pub async fn members(&self, team: &TeamId) -> Result<Vec<Member>, AccountError> {
        Ok(self.store.members(team).await?)
    }

    /// The teams `account` is on, the one they joined first first.
    pub async fn memberships(&self, account: &GitHubAccount) -> Result<Vec<Membership>, AccountError> {
        Ok(self.store.memberships(account).await?)
    }

    /// The team someone signed in with GitHub acts for, and the login they are listed there by: the first they
    /// joined. Someone on no team whom one has asked acts for none until they have said which it is to be (`Invited`).
    /// Open to sign-up, anyone else on no team is made the first member of a team of their own (`found`), and someone
    /// removed from every team gets a new one on their next request. Closed, someone on no team acts for none. A team
    /// of one's own may need a GitHub account so many days old, made when GitHub said: someone younger is refused with
    /// how long to wait.
    pub async fn team_of(&self, user: &GitHubUser) -> Result<Option<Membership>, AccountError> {
        match self.store.memberships(&user.account()).await?.into_iter().next() {
            Some(first) => Ok(Some(first)),
            None => self.of_no_team(user).await,
        }
    }

    /// `team_of` for someone who was just found to be on no team.
    async fn of_no_team(&self, user: &GitHubUser) -> Result<Option<Membership>, AccountError> {
        if let Some(asked) = self.store.invited(&user.account()).await?.into_iter().next() {
            return Err(AccountError::Invited(asked));
        }
        if !self.open_sign_up {
            return Ok(None);
        }
        Ok(Some(self.found(user).await?))
    }

    /// Whether `account`, someone signed in with GitHub, is a member of `team`.
    pub async fn is_member(&self, team: &TeamId, account: &GitHubAccount) -> Result<bool, AccountError> {
        Ok(self.store.members(team).await?.iter().any(|m| m.is(account)))
    }

    /// Whether `team` lists `login`: whose a kept token is, as it is kept under the login its member is listed by.
    /// Never who someone signed in is (`is_member`), so it stays in this crate.
    pub(crate) async fn lists(&self, team: &TeamId, login: &GitHubLogin) -> Result<bool, AccountError> {
        Ok(self.store.members(team).await?.iter().any(|m| m.login == *login))
    }

    /// Whether `account` is who `project`'s policy means by the login it goes by: the first account to ask, until
    /// the policy stops naming that login (`forget_named`).
    pub async fn is_named(&self, project: &ProjectId, account: &GitHubAccount) -> Result<bool, AccountError> {
        Ok(self.store.is_named(project, account).await?)
    }

    pub async fn forget_named(&self, project: &ProjectId, login: &GitHubLogin) -> Result<(), AccountError> {
        Ok(self.store.forget_named(project, login).await?)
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
    /// or the session is over). Every request of a browser asks this, so a member is let in on one read, and nothing of
    /// it is remembered: signed out or removed, they are so on the next.
    pub async fn session_caller(&self, token: &str) -> Result<SessionCaller, AccountError> {
        let found = self.store.session_with_teams(&self.tokens.digest(token)).await?;
        let Some((session, teams)) = found.filter(|(session, _)| self.clock.now() < session.until) else {
            return Ok(SessionCaller::SignedOut);
        };
        let on = match teams.into_iter().next() {
            Some(first) => Ok(Some(first)),
            None => self.of_no_team(&session.user).await,
        };
        Ok(match on {
            Ok(Some(on)) => SessionCaller::Member(on.team, Caller::Member(on.login)),
            Ok(None) => SessionCaller::OnNoTeam(session.user.login),
            Err(AccountError::TooNew(too_new)) => SessionCaller::TooNew(too_new),
            Err(AccountError::Invited(asked)) => SessionCaller::Invited(asked),
            Err(error) => return Err(error),
        })
    }

    /// Signs a browser out: its session stops working at once, wherever its cookie is kept.
    pub async fn sign_out(&self, token: &str) -> Result<(), AccountError> {
        Ok(self.store.end_session(&self.tokens.digest(token)).await?)
    }

    /// A personal API token for a member, shown once, and the moment it stops (decision 0066).
    pub async fn issue_token(&self, team: &TeamId, account: &GitHubAccount) -> Result<Issued, AccountError> {
        self.issue(team, account, None).await
    }

    /// The same for an MCP client a member let in (decision 0161): kept with what the client calls itself, so the list of
    /// tokens and the activity log tell it from the member.
    pub async fn issue_client_token(
        &self,
        team: &TeamId,
        account: &GitHubAccount,
        client: &McpClient,
        access: ClientAccess,
    ) -> Result<Issued, AccountError> {
        self.issue(team, account, Some(ClientGrant { name: client.name.clone(), access })).await
    }

    async fn issue(
        &self,
        team: &TeamId,
        account: &GitHubAccount,
        client: Option<ClientGrant>,
    ) -> Result<Issued, AccountError> {
        let members = self.store.members(team).await?;
        let Some(member) = members.into_iter().find(|m| m.is(account)) else {
            return Err(AccountError::NotAMember(account.login().clone()));
        };
        let token = self.tokens.issue();
        let id = self.ids.next("tok");
        let now = self.clock.now();
        let expires_at = personal_token_expires(now);
        let kept = ApiToken {
            id: id.clone(),
            team: team.clone(),
            digest: self.tokens.digest(&token),
            login: Some(member.login),
            created_at: now,
            expires_at,
            agent: None,
            client,
        };
        if !self.store.add_token(kept).await? {
            return Err(AccountError::NotAMember(account.login().clone()));
        }
        Ok(Issued { id, token, expires_at })
    }
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
pub(crate) mod tests;
