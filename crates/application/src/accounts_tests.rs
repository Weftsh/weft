//! The account use cases, on the fakes.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryAccounts, SequentialIds, TestTokens};
use weft_domain::{ProjectSlug, Readable};
use weft_testkit::block_on;

use super::*;

pub(crate) struct World {
    store: MemoryAccounts,
    tokens: TestTokens,
    pub(crate) clock: ManualClock,
    ids: SequentialIds,
    open_sign_up: bool,
    min_account_days: Option<u32>,
}

impl World {
    pub(crate) fn new() -> Self {
        Self {
            store: MemoryAccounts::default(),
            tokens: TestTokens::default(),
            clock: ManualClock::at(1_000),
            ids: SequentialIds::default(),
            open_sign_up: false,
            min_account_days: None,
        }
    }

    pub(crate) fn open_to_sign_up() -> Self {
        Self { open_sign_up: true, ..Self::new() }
    }

    /// Open to sign-up for GitHub accounts at least `days` old, on the 400th day after the epoch.
    pub(crate) fn open_from(days: u32) -> Self {
        let clock = ManualClock::at(400 * DAY_MS);
        Self { open_sign_up: true, min_account_days: Some(days), clock, ..Self::new() }
    }

    pub(crate) fn accounts(&self) -> Accounts<'_, MemoryAccounts, TestTokens, ManualClock, SequentialIds> {
        Accounts {
            store: &self.store,
            tokens: &self.tokens,
            clock: &self.clock,
            ids: &self.ids,
            open_sign_up: self.open_sign_up,
            min_account_days: self.min_account_days,
        }
    }
}

const DAY_MS: u64 = 24 * 3_600_000;

/// `days` days before the 400th day after the epoch.
fn days_ago(days: u64) -> Option<Timestamp> {
    Some(Timestamp::from_millis((400 - days) * DAY_MS))
}

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

pub(crate) fn octocat() -> GitHubUser {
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

/// Octocat, with an account made `days` days before the 400th day after the epoch.
pub(crate) fn made(days: u64) -> GitHubUser {
    GitHubUser { created_at: days_ago(days), ..octocat() }
}

/// The team someone signed in acts for.
pub(crate) fn acts_for(world: &World, user: &GitHubUser) -> Result<Option<TeamId>, AccountError> {
    block_on(world.accounts().team_of(user)).map(|on| on.map(|on| on.team))
}

/// Every team octocat is on.
fn teams(world: &World) -> Vec<TeamId> {
    let on = block_on(world.accounts().memberships(&octocat().account())).unwrap();
    on.into_iter().map(|on| on.team).collect()
}

#[test]
fn issues_a_token_to_a_member_only_and_stops_it_when_they_leave() {
    let world = World::new();
    let (login, account) = (octocat().login, octocat().account());
    let refused = block_on(world.accounts().issue_token(&team(), &account));
    assert_eq!(refused, Err(AccountError::NotAMember(login.clone())));
    block_on(world.accounts().add_member(&team(), "OctoCat")).unwrap();
    let token = block_on(world.accounts().issue_token(&team(), &account)).unwrap().token;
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
    let issued = block_on(world.accounts().issue_token(&team(), &octocat().account())).unwrap();
    assert_eq!(issued.expires_at, made.plus(Duration::from_secs(90 * 24 * 3600)));
    let listed = block_on(world.accounts().tokens(&team())).unwrap();
    assert_eq!(listed.iter().map(|t| t.expires_at).collect::<Vec<_>>(), [issued.expires_at]);
    let works = || block_on(world.accounts().caller_for(&issued.token)).unwrap().is_some();
    world.clock.advance(Duration::from_secs(90 * 24 * 3600 - 1));
    assert!(works(), "it works up to its last second");
    world.clock.advance(Duration::from_secs(1));
    assert!(!works(), "and stops at the moment it runs out");
}

/// The client acts as its member, for as long as they are one, and whoever asks whose token it is learns which client.
#[test]
fn a_token_given_to_an_mcp_client_acts_as_its_member_and_is_kept_with_the_clients_name() {
    let world = World::new();
    let (login, account) = (octocat().login, octocat().account());
    let client = McpClient::register(Some("Claude Code"), &["http://127.0.0.1/callback"]).unwrap();
    let refused =
        block_on(world.accounts().issue_client_token(&team(), &account, &client, ClientAccess::Full));
    assert_eq!(refused, Err(AccountError::NotAMember(login.clone())));
    block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
    let given = block_on(world.accounts().issue_client_token(&team(), &account, &client, ClientAccess::Full))
        .unwrap();
    let held = block_on(world.accounts().holder_of(&given.token)).unwrap().unwrap();
    assert_eq!(held.caller, Caller::Member(login));
    let through = held.through.unwrap();
    assert_eq!((through.client.as_str(), &through.token_id), ("Claude Code", &given.id));
    let own = block_on(world.accounts().issue_token(&team(), &account)).unwrap();
    assert_eq!(block_on(world.accounts().holder_of(&own.token)).unwrap().unwrap().through, None);
    block_on(world.accounts().remove_member(&team(), "octocat")).unwrap();
    assert_eq!(block_on(world.accounts().holder_of(&given.token)), Ok(None));
}

/// Let in to read alone, it is no member: it is a caller of its own, that says which client it is, whose, and what it may
/// read, and it goes when its member does.
#[test]
fn a_client_let_in_to_read_alone_is_not_its_member() {
    let world = World::new();
    let (login, account) = (octocat().login, octocat().account());
    let client = McpClient::register(Some("Claude"), &["https://claude.ai/api/mcp/auth_callback"]).unwrap();
    block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
    let chosen = Readable::these([ProjectId::parse("prj_1").unwrap()].into()).unwrap();
    for reads in [Readable::Every, chosen] {
        let access = ClientAccess::Read(reads.clone());
        let given =
            block_on(world.accounts().issue_client_token(&team(), &account, &client, access)).unwrap();
        let held = block_on(world.accounts().holder_of(&given.token)).unwrap().unwrap();
        let reader = Caller::Reader { id: given.id, client: "Claude".to_owned(), of: login.clone(), reads };
        assert_eq!((&held.caller, &held.through), (&reader, &None));
        // Nor can it make itself a token that does more.
        let ask = crate::agent_tokens::NewAgentToken {
            name: "more".to_owned(),
            project: ProjectSlug::parse("shop").unwrap(),
            reach: None,
            days: None,
        };
        let made = block_on(world.accounts().make_agent_token(&team(), &reader, ask));
        assert!(matches!(made, Err(AccountError::AgentsCannotMakeTokens)), "{made:?}");
    }
    let tokens = block_on(world.accounts().tokens(&team())).unwrap();
    block_on(world.accounts().remove_member(&team(), "octocat")).unwrap();
    assert_eq!(tokens.len(), 2);
    assert_eq!(block_on(world.accounts().tokens(&team())), Ok(Vec::new()));
}

#[test]
fn an_issued_token_never_shows_in_debug_output() {
    let world = World::new();
    block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
    let issued = block_on(world.accounts().issue_token(&team(), &octocat().account())).unwrap();
    let shown = format!("{issued:?} {:?}", Ok::<_, AccountError>(issued.clone()));
    assert!(!shown.contains(&issued.token), "{shown}");
    assert!(shown.contains("expires_at"), "{shown}");
}

#[test]
fn refuses_a_token_it_never_issued_and_acts_for_the_team_a_token_was_made_in() {
    let world = World::new();
    let other = TeamId::parse("team_b").unwrap();
    block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
    block_on(world.accounts().add_member(&other, "octocat")).unwrap();
    let token = block_on(world.accounts().issue_token(&team(), &octocat().account())).unwrap().token;
    let theirs = block_on(world.accounts().issue_token(&other, &octocat().account())).unwrap().token;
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
    assert_eq!(block_on(world.accounts().session_caller(&cookie)), Ok(SessionCaller::Member(other, member)));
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
    assert_eq!(acts_for(&world, &octocat()), Ok(Some(own.clone())));
    assert_eq!(teams(&world), std::slice::from_ref(&own));
    let members = block_on(world.accounts().members(&own)).unwrap();
    assert_eq!(members.iter().map(|m| m.login.as_str()).collect::<Vec<_>>(), ["octocat"]);
}

#[test]
fn open_to_sign_up_a_member_acts_for_their_team_and_gets_no_other() {
    let world = World::open_to_sign_up();
    block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
    assert_eq!(acts_for(&world, &octocat()), Ok(Some(team())));
    assert_eq!(teams(&world), [team()]);
    // Removed from every team, they get a team of their own on their next request, not the one they left.
    block_on(world.accounts().add_member(&team(), "hubot")).unwrap();
    block_on(world.accounts().remove_member(&team(), "octocat")).unwrap();
    let own = TeamId::own(&octocat().login);
    assert_eq!(acts_for(&world, &octocat()), Ok(Some(own)));
    assert!(!block_on(world.accounts().is_member(&team(), &octocat().account())).unwrap());
}

#[test]
fn closed_to_sign_up_someone_on_no_team_stays_on_none() {
    let world = World::new();
    assert_eq!(acts_for(&world, &octocat()), Ok(None));
    assert_eq!(teams(&world), []);
}

#[test]
fn says_whether_a_member_was_new() {
    let world = World::new();
    assert!(block_on(world.accounts().add_member(&team(), "octocat")).unwrap().1);
    assert!(!block_on(world.accounts().add_member(&team(), "@OctoCat")).unwrap().1);
    let bad = block_on(world.accounts().add_member(&team(), "not a login"));
    assert!(matches!(bad, Err(AccountError::InvalidLogin(_))));
}

#[test]
fn a_github_account_too_new_gets_no_team_of_its_own_and_is_told_when_it_will() {
    let world = World::open_from(30);
    let login = octocat().login;
    let refused = acts_for(&world, &made(3)).unwrap_err();
    assert_eq!(
        refused,
        AccountError::TooNew(TooNew::Days { login: login.clone(), old: 3, needs: 30, wait: 27 })
    );
    assert!(refused.to_string().starts_with("octocat's GitHub account is 3 days old"), "{refused}");
    assert_eq!(teams(&world), [], "no team was made");
    assert_eq!(acts_for(&world, &made(30)), Ok(Some(TeamId::own(&login))));
}

#[test]
fn a_session_too_new_for_a_team_says_why_and_one_of_unknown_age_signs_in_again() {
    let world = World::open_from(30);
    let young = made(29);
    let cookie = block_on(world.accounts().sign_in(young)).unwrap();
    let caller = block_on(world.accounts().session_caller(&cookie)).unwrap();
    let too_new = TooNew::Days { login: octocat().login, old: 29, needs: 30, wait: 1 };
    assert_eq!(caller, SessionCaller::TooNew(too_new));
    let unknown = block_on(world.accounts().sign_in(octocat())).unwrap();
    let caller = block_on(world.accounts().session_caller(&unknown)).unwrap();
    assert_eq!(caller, SessionCaller::TooNew(TooNew::Unknown(octocat().login)));
}

#[test]
fn a_member_a_team_added_acts_for_it_however_new_their_account() {
    let world = World::open_from(30);
    block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
    let young = made(1);
    let cookie = block_on(world.accounts().sign_in(young)).unwrap();
    let member = SessionCaller::Member(team(), Caller::Member(octocat().login));
    assert_eq!(block_on(world.accounts().session_caller(&cookie)), Ok(member));
}

#[test]
fn closed_to_sign_up_the_age_is_never_asked() {
    let world = World { min_account_days: Some(30), ..World::new() };
    assert_eq!(acts_for(&world, &made(1)), Ok(None));
}

/// GitHub gives a login that was given up to whoever asks next: they are not its member, and get a team of their own.
#[test]
fn another_account_under_a_members_login_acts_for_a_team_of_its_own_and_never_for_theirs() {
    let world = World::open_to_sign_up();
    let hers = block_on(world.accounts().sign_in(octocat())).unwrap();
    let own = TeamId::own(&octocat().login);
    let member = SessionCaller::Member(own.clone(), Caller::Member(octocat().login));
    assert_eq!(block_on(world.accounts().session_caller(&hers)), Ok(member.clone()));
    let taker = GitHubUser { id: 9, ..octocat() };
    let theirs = block_on(world.accounts().sign_in(taker.clone())).unwrap();
    let Ok(SessionCaller::Member(team, _)) = block_on(world.accounts().session_caller(&theirs)) else {
        panic!("on no team")
    };
    assert_ne!(team, own);
    let refused = block_on(world.accounts().issue_token(&own, &taker.account()));
    assert_eq!(refused, Err(AccountError::NotAMember(octocat().login)));
    assert_eq!(block_on(world.accounts().session_caller(&hers)), Ok(member), "she goes on");
}

#[test]
fn a_token_is_kept_under_the_login_its_member_is_listed_by() {
    let world = World::new();
    block_on(world.accounts().add_member(&team(), "octocat")).unwrap();
    let before = block_on(world.accounts().sign_in(octocat())).unwrap();
    let dev = GitHubLogin::parse("octocat-dev").unwrap();
    block_on(world.accounts().sign_in(GitHubUser { login: dev.clone(), ..octocat() })).unwrap();
    // A browser still signed in under the login she had: the same person, and her token acts for her.
    let member = SessionCaller::Member(team(), Caller::Member(dev.clone()));
    assert_eq!(block_on(world.accounts().session_caller(&before)), Ok(member));
    let token = block_on(world.accounts().issue_token(&team(), &octocat().account())).unwrap().token;
    let acts = block_on(world.accounts().caller_for(&token));
    assert_eq!(acts, Ok(Some((team(), Caller::Member(dev)))));
}

/// The attack: whoever founded a team, and was removed from it by the people who run it now, asks again.
#[test]
fn a_founder_a_co_member_removed_is_never_put_back_on_the_team_they_founded() {
    let world = World::open_to_sign_up();
    let cookie = block_on(world.accounts().sign_in(octocat())).unwrap();
    let own = acts_for(&world, &octocat()).unwrap().unwrap();
    let token = block_on(world.accounts().issue_token(&own, &octocat().account())).unwrap().token;
    block_on(world.accounts().add_member(&own, "hubot")).unwrap();
    block_on(world.accounts().remove_member(&own, "octocat")).unwrap();
    let next = acts_for(&world, &octocat()).unwrap().unwrap();
    assert_ne!(next, own);
    let member = SessionCaller::Member(next.clone(), Caller::Member(octocat().login));
    assert_eq!(block_on(world.accounts().session_caller(&cookie)), Ok(member), "their open browser as well");
    assert_eq!(teams(&world), [next]);
    assert_eq!(block_on(world.accounts().caller_for(&token)), Ok(None));
}

#[test]
fn the_last_member_of_a_team_sign_up_made_stays_so_somebody_can_act_for_it() {
    let world = World::open_to_sign_up();
    let own = acts_for(&world, &octocat()).unwrap().unwrap();
    let refused = block_on(world.accounts().remove_member(&own, "octocat"));
    assert_eq!(refused, Err(AccountError::LastMember(octocat().login)));
    assert!(!block_on(world.accounts().remove_member(&own, "hubot")).unwrap().1, "nobody's place");
    // The operator's token acts for the first team, and can always add someone to it.
    block_on(world.accounts().add_member(&TeamId::first(), "monalisa")).unwrap();
    assert!(block_on(world.accounts().remove_member(&TeamId::first(), "monalisa")).unwrap().1);
}
