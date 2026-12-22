use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryAccounts, SequentialIds, TestTokens};
use weft_domain::{GitHubLogin, Member, Timestamp, TokenError};
use weft_ports::AccountStore as _;
use weft_testkit::block_on;

use super::*;

struct World {
    store: MemoryAccounts,
    tokens: TestTokens,
    clock: ManualClock,
    ids: SequentialIds,
}

impl World {
    fn new() -> Self {
        let world = Self {
            store: MemoryAccounts::default(),
            tokens: TestTokens::default(),
            clock: ManualClock::at(1_000),
            ids: SequentialIds::default(),
        };
        let alice = Member { login: alice(), github_id: None, added_at: Timestamp::from_millis(0) };
        block_on(world.store.add_member(&team(), alice)).unwrap();
        world
    }

    fn accounts(&self) -> Accounts<'_, MemoryAccounts, TestTokens, ManualClock, SequentialIds> {
        Accounts {
            store: &self.store,
            tokens: &self.tokens,
            clock: &self.clock,
            ids: &self.ids,
            open_sign_up: false,
            min_account_days: None,
        }
    }

    fn make(&self, by: &Caller, new: NewAgentToken) -> Result<(String, ApiToken), AccountError> {
        block_on(self.accounts().make_agent_token(&team(), by, new))
    }

    fn caller(&self, token: &str) -> Option<Caller> {
        block_on(self.accounts().caller_for(token)).unwrap().map(|(acting, caller)| {
            assert_eq!(acting, team(), "a token acts for the team it was made in");
            caller
        })
    }
}

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

fn alice() -> GitHubLogin {
    GitHubLogin::parse("alice").unwrap()
}

fn claude() -> NewAgentToken {
    NewAgentToken {
        name: "claude".to_owned(),
        project: ProjectSlug::parse("shop").unwrap(),
        reach: None,
        days: None,
    }
}

#[test]
fn makes_a_previews_token_for_thirty_days_that_acts_for_its_maker() {
    let world = World::new();
    let (token, kept) = world.make(&Caller::Member(alice()), claude()).unwrap();
    let grant = kept.agent.clone().unwrap();
    assert_eq!(
        (grant.scope.reach, kept.expires_at),
        (Reach::Previews, Timestamp::from_millis(1_000 + 30 * 86_400_000))
    );
    assert_ne!(kept.digest, token, "only a digest is kept");
    let caller = world.caller(&token).unwrap();
    assert_eq!(
        caller,
        Caller::Agent { id: kept.id, name: "claude".to_owned(), of: Some(alice()), scope: grant.scope }
    );
    assert_eq!(caller.named(), "agent token claude (tok_1) of alice");
}

#[test]
fn a_token_the_operator_makes_is_the_operators() {
    let world = World::new();
    let new = NewAgentToken { reach: Some("production".to_owned()), days: Some(7), ..claude() };
    let (token, _) = world.make(&Caller::Operator, new).unwrap();
    let Some(Caller::Agent { of, scope, .. }) = world.caller(&token) else { panic!("not an agent") };
    assert_eq!((of, scope.reach), (None, Reach::Production));
}

#[test]
fn an_agent_an_app_or_someone_off_the_team_cannot_make_a_token() {
    let world = World::new();
    let (token, _) = world.make(&Caller::Operator, claude()).unwrap();
    let agent = world.caller(&token).unwrap();
    assert_eq!(world.make(&agent, claude()), Err(AccountError::AgentsCannotMakeTokens));
    let app = Caller::App(weft_domain::AppKey {
        team: weft_domain::TeamId::first(),
        project: weft_domain::ProjectSlug::parse("shop").unwrap(),
        environment: weft_domain::EnvTarget::Production,
        generation: 0,
    });
    assert_eq!(world.make(&app, claude()), Err(AccountError::AppsCannotMakeTokens));
    let mallory = GitHubLogin::parse("mallory").unwrap();
    assert_eq!(
        world.make(&Caller::Member(mallory.clone()), claude()),
        Err(AccountError::NotAMember(mallory))
    );
}

#[test]
fn refuses_a_name_reach_or_length_it_does_not_take() {
    let world = World::new();
    let bad_name = NewAgentToken { name: "two words".to_owned(), ..claude() };
    assert!(matches!(world.make(&Caller::Operator, bad_name), Err(AccountError::Token(TokenError::Name(_)))));
    let billing = NewAgentToken { reach: Some("billing".to_owned()), ..claude() };
    assert!(matches!(world.make(&Caller::Operator, billing), Err(AccountError::Token(TokenError::Reach(_)))));
    let forever = NewAgentToken { days: Some(3650), ..claude() };
    assert_eq!(world.make(&Caller::Operator, forever), Err(AccountError::Token(TokenError::Days(3650))));
    assert!(block_on(world.accounts().tokens(&team())).unwrap().is_empty(), "nothing was kept");
}

#[test]
fn a_token_stops_on_its_last_day_when_its_maker_leaves_and_when_revoked() {
    let world = World::new();
    let one_day = NewAgentToken { days: Some(1), ..claude() };
    let (short, _) = world.make(&Caller::Member(alice()), one_day).unwrap();
    let (revoked, kept) = world.make(&Caller::Operator, claude()).unwrap();
    let (alices, _) = world.make(&Caller::Member(alice()), claude()).unwrap();
    let other = TeamId::parse("team_b").unwrap();
    assert!(
        !block_on(world.accounts().revoke_token(&other, &kept.id)).unwrap(),
        "not another team's to revoke"
    );
    assert!(block_on(world.accounts().revoke_token(&team(), &kept.id)).unwrap());
    assert_eq!(world.caller(&revoked), None);
    world.clock.advance(Duration::from_secs(86_400));
    assert_eq!(world.caller(&short), None, "it has run out");
    assert!(world.caller(&alices).is_some());
    block_on(world.store.remove_member(&team(), &alice())).unwrap();
    assert_eq!(world.caller(&alices), None, "its maker left the team");
}
