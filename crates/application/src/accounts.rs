//! Members, sign-in sessions and personal API tokens (decision 0013; agents' tokens are `agent_tokens`): anyone may prove who they are with
//! GitHub; only the team's members act. Sessions and tokens are random, and kept as digests.

use weft_domain::{
    ApiToken, Caller, GitHubLogin, GitHubUser, LoginError, Member, SESSION_LENGTH, SignedIn, TeamId,
    Timestamp, TokenError, personal_token_expires,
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
    /// A member, acting for this team.
    Member(TeamId, Caller),
}

/// A personal token `weft login` takes back, shown this once, and the moment it stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issued {
    pub token: String,
    pub expires_at: Timestamp,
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
    /// (`specs/tla/SignUp.tla`). Closed, someone on no team acts for none.
    pub async fn team_of(&self, login: &GitHubLogin) -> Result<Option<TeamId>, AccountError> {
        if let Some(team) = self.store.teams_of(login).await?.into_iter().next() {
            return Ok(Some(team));
        }
        if !self.open_sign_up {
            return Ok(None);
        }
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
    /// first, as `weft login`'s token does; or why it acts for nobody (on no team, or the session is over).
    pub async fn session_caller(&self, token: &str) -> Result<SessionCaller, AccountError> {
        let Some(session) = self.signed_in(token).await? else { return Ok(SessionCaller::SignedOut) };
        let login = session.user.login;
        Ok(match self.team_of(&login).await? {
            Some(team) => SessionCaller::Member(team, Caller::Member(login)),
            None => SessionCaller::OnNoTeam(login),
        })
    }

    /// Signs a browser out: its session stops working at once, wherever its cookie is kept.
    pub async fn sign_out(&self, token: &str) -> Result<(), AccountError> {
        Ok(self.store.end_session(&self.tokens.digest(token)).await?)
    }

    /// A personal API token for a member, shown once, and the moment it stops (decision 0066).
    pub async fn issue_token(&self, team: &TeamId, login: &GitHubLogin) -> Result<Issued, AccountError> {
        if !self.is_member(team, login).await? {
            return Err(AccountError::NotAMember(login.clone()));
        }
        let token = self.tokens.issue();
        let id = self.ids.next("tok");
        let now = self.clock.now();
        let expires_at = personal_token_expires(now);
        let kept = ApiToken {
            id,
            team: team.clone(),
            digest: self.tokens.digest(&token),
            login: Some(login.clone()),
            created_at: now,
            expires_at,
            agent: None,
        };
        self.store.add_token(kept).await?;
        Ok(Issued { token, expires_at })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use weft_adapter_fakes::{ManualClock, MemoryAccounts, SequentialIds, TestTokens};
    use weft_testkit::block_on;

    use super::*;

    struct World {
        store: MemoryAccounts,
        tokens: TestTokens,
        clock: ManualClock,
        ids: SequentialIds,
        open_sign_up: bool,
    }

    impl World {
        fn new() -> Self {
            Self {
                store: MemoryAccounts::default(),
                tokens: TestTokens::default(),
                clock: ManualClock::at(1_000),
                ids: SequentialIds::default(),
                open_sign_up: false,
            }
        }

        fn open_to_sign_up() -> Self {
            Self { open_sign_up: true, ..Self::new() }
        }

        fn accounts(&self) -> Accounts<'_, MemoryAccounts, TestTokens, ManualClock, SequentialIds> {
            Accounts {
                store: &self.store,
                tokens: &self.tokens,
                clock: &self.clock,
                ids: &self.ids,
                open_sign_up: self.open_sign_up,
            }
        }
    }

    fn team() -> TeamId {
        TeamId::parse("team_a").unwrap()
    }

    fn octocat() -> GitHubUser {
        GitHubUser {
            id: 1,
            login: GitHubLogin::parse("octocat").unwrap(),
            name: None,
            orgs: BTreeSet::new(),
            teams: BTreeSet::new(),
            admin_of: BTreeSet::new(),
            created_at: None,
        }
    }

    #[test]
    fn issues_a_token_to_a_member_only_and_stops_it_when_they_leave() {
        let world = World::new();
        let login = octocat().login;
        let refused = block_on(world.accounts().issue_token(&team(), &login));
        assert_eq!(refused, Err(AccountError::NotAMember(login.clone())));
        block_on(world.accounts().add_member(&team(), "OctoCat")).unwrap();
        let token = block_on(world.accounts().issue_token(&team(), &login)).unwrap().token;
        let found = block_on(world.accounts().caller_for(&token));
        assert_eq!(found, Ok(Some((team(), Caller::Member(login)))));
        block_on(world.accounts().remove_member(&team(), "octocat")).unwrap();
        assert_eq!(block_on(world.accounts().caller_for(&token)), Ok(None));
    }

    #[test]
    fn a_personal_token_works_for_ninety_days_then_stops() {
        let world = World::new();
        block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
        let made = world.clock.now();
        let issued = block_on(world.accounts().issue_token(&team(), &octocat().login)).unwrap();
        assert_eq!(issued.expires_at, made.plus(Duration::from_secs(90 * 24 * 3600)));
        let listed = block_on(world.accounts().tokens(&team())).unwrap();
        assert_eq!(listed.iter().map(|t| t.expires_at).collect::<Vec<_>>(), [issued.expires_at]);
        let works = || block_on(world.accounts().caller_for(&issued.token)).unwrap().is_some();
        world.clock.advance(Duration::from_secs(90 * 24 * 3600 - 1));
        assert!(works(), "it works up to its last second");
        world.clock.advance(Duration::from_secs(1));
        assert!(!works(), "and stops at the moment it runs out");
    }

    #[test]
    fn refuses_a_token_it_never_issued_and_acts_for_the_team_a_token_was_made_in() {
        let world = World::new();
        let other = TeamId::parse("team_b").unwrap();
        block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
        block_on(world.accounts().add_member(&other, "octocat")).unwrap();
        let token = block_on(world.accounts().issue_token(&team(), &octocat().login)).unwrap().token;
        let theirs = block_on(world.accounts().issue_token(&other, &octocat().login)).unwrap().token;
        assert_eq!(block_on(world.accounts().caller_for("made-up")), Ok(None));
        let teams = |token: &str| block_on(world.accounts().caller_for(token)).unwrap().map(|(team, _)| team);
        assert_eq!((teams(&token), teams(&theirs)), (Some(team()), Some(other.clone())));
        block_on(world.accounts().remove_member(&other, "octocat")).unwrap();
        assert_eq!(teams(&theirs), None, "a member who leaves one team keeps only the other's tokens");
        assert_eq!(teams(&token), Some(team()));
    }

    #[test]
    fn ends_a_session_after_twelve_hours() {
        let world = World::new();
        let cookie = block_on(world.accounts().sign_in(octocat())).unwrap();
        let found = block_on(world.accounts().signed_in(&cookie)).unwrap().unwrap();
        assert_eq!(found.user.login.as_str(), "octocat");
        assert_eq!(block_on(world.accounts().signed_in("someone-elses")), Ok(None));
        world.clock.advance(Duration::from_secs(12 * 60 * 60));
        assert_eq!(block_on(world.accounts().signed_in(&cookie)), Ok(None));
    }

    #[test]
    fn a_session_acts_for_its_members_first_team_until_they_leave_it_or_sign_out() {
        let world = World::new();
        let cookie = block_on(world.accounts().sign_in(octocat())).unwrap();
        let on_no_team = SessionCaller::OnNoTeam(octocat().login);
        assert_eq!(block_on(world.accounts().session_caller(&cookie)), Ok(on_no_team), "on no team yet");
        let other = TeamId::parse("team_b").unwrap();
        block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
        block_on(world.accounts().add_member(&other, "octocat")).unwrap();
        let member = Caller::Member(octocat().login);
        assert_eq!(
            block_on(world.accounts().session_caller(&cookie)),
            Ok(SessionCaller::Member(team(), member.clone()))
        );
        block_on(world.accounts().remove_member(&team(), "octocat")).unwrap();
        assert_eq!(
            block_on(world.accounts().session_caller(&cookie)),
            Ok(SessionCaller::Member(other, member))
        );
        block_on(world.accounts().sign_out(&cookie)).unwrap();
        assert_eq!(block_on(world.accounts().session_caller(&cookie)), Ok(SessionCaller::SignedOut));
        assert_eq!(block_on(world.accounts().signed_in(&cookie)), Ok(None));
    }

    #[test]
    fn open_to_sign_up_someone_on_no_team_gets_one_of_their_own_once_however_often_they_ask() {
        let world = World::open_to_sign_up();
        let cookie = block_on(world.accounts().sign_in(octocat())).unwrap();
        let own = TeamId::own(&octocat().login);
        let member = SessionCaller::Member(own.clone(), Caller::Member(octocat().login));
        assert_eq!(block_on(world.accounts().session_caller(&cookie)), Ok(member.clone()));
        assert_eq!(block_on(world.accounts().session_caller(&cookie)), Ok(member));
        assert_eq!(block_on(world.accounts().team_of(&octocat().login)), Ok(Some(own.clone())));
        assert_eq!(block_on(world.accounts().teams_of(&octocat().login)), Ok(vec![own.clone()]));
        let members = block_on(world.accounts().members(&own)).unwrap();
        assert_eq!(members.iter().map(|m| m.login.as_str()).collect::<Vec<_>>(), ["octocat"]);
    }

    #[test]
    fn open_to_sign_up_a_member_acts_for_their_team_and_gets_no_other() {
        let world = World::open_to_sign_up();
        block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
        assert_eq!(block_on(world.accounts().team_of(&octocat().login)), Ok(Some(team())));
        assert_eq!(block_on(world.accounts().teams_of(&octocat().login)), Ok(vec![team()]));
        // Removed from every team, they get a team of their own on their next request, not the one they left.
        block_on(world.accounts().remove_member(&team(), "octocat")).unwrap();
        let own = TeamId::own(&octocat().login);
        assert_eq!(block_on(world.accounts().team_of(&octocat().login)), Ok(Some(own)));
        assert!(!block_on(world.accounts().is_member(&team(), &octocat().login)).unwrap());
    }

    #[test]
    fn closed_to_sign_up_someone_on_no_team_stays_on_none() {
        let world = World::new();
        assert_eq!(block_on(world.accounts().team_of(&octocat().login)), Ok(None));
        assert_eq!(block_on(world.accounts().teams_of(&octocat().login)), Ok(vec![]));
    }

    #[test]
    fn says_whether_a_member_was_new() {
        let world = World::new();
        assert!(block_on(world.accounts().add_member(&team(), "octocat")).unwrap().1);
        assert!(!block_on(world.accounts().add_member(&team(), "@OctoCat")).unwrap().1);
        let bad = block_on(world.accounts().add_member(&team(), "not a login"));
        assert!(matches!(bad, Err(AccountError::InvalidLogin(_))));
    }
}
