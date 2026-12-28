use weft_adapter_fakes::{FakeCloud, ManualClock, MemoryClouds, SequentialIds, TestSealer};
use weft_testkit::block_on;

use weft_domain::NeedsPlan;
use weft_ports::ComputeProvider;

use super::*;
use crate::server_install::test_release;

struct World {
    team: TeamId,
    store: MemoryClouds,
    sealer: TestSealer,
    ids: SequentialIds,
    clock: ManualClock,
    cloud: FakeCloud,
}

fn world() -> World {
    World {
        team: TeamId::first(),
        store: MemoryClouds::default(),
        sealer: TestSealer::default(),
        ids: SequentialIds::default(),
        clock: ManualClock::at(5),
        cloud: FakeCloud::for_token("provider-token"),
    }
}

impl World {
    fn clouds(&self) -> Clouds<'_, MemoryClouds, TestSealer, SequentialIds, ManualClock> {
        Clouds {
            team: &self.team,
            store: &self.store,
            sealer: &self.sealer,
            ids: &self.ids,
            clock: &self.clock,
        }
    }

    fn connect(&self, limit: &str) -> Result<CloudAccount, CloudError> {
        block_on(self.clouds().connect(&self.cloud, CloudKind::Hetzner, "fra1", limit, "provider-token"))
    }
}

#[test]
fn checks_the_token_before_keeping_it_sealed() {
    let world = world();
    let refused = block_on(world.clouds().connect(&world.cloud, CloudKind::Hetzner, "fra1", "3", "wrong"));
    assert!(matches!(refused, Err(CloudError::TokenRefused { kind: "hetzner", .. })), "{refused:?}");
    let account = world.connect("3").unwrap();
    assert_eq!((account.region.as_str(), account.max_servers), ("fra1", 3));
    let opened = world.sealer.open(&account.sealed_token, "cloud-token/team_default/hetzner").unwrap();
    assert_eq!(opened, "provider-token");
    assert!(world.connect("0").is_err() && world.connect("lots").is_err());
}

#[test]
fn a_token_moved_to_another_teams_account_does_not_open() {
    let world = world();
    let kept = world.connect("3").unwrap();
    // Someone with the database copies the first team's row to globex.
    let globex = TeamId::parse("team_globex").unwrap();
    block_on(world.store.connect(CloudAccount { team: globex.clone(), ..kept })).unwrap();
    let theirs = Clouds { team: &globex, ..world.clouds() };
    let opened = block_on(theirs.account(CloudKind::Hetzner));
    assert!(matches!(opened, Err(CloudError::TokenDoesNotOpen)), "{opened:?}");
    let (_, token) = block_on(world.clouds().account(CloudKind::Hetzner)).unwrap();
    assert_eq!(token, "provider-token", "where it belongs, it opens");
}

#[test]
fn refuses_a_region_the_provider_lacks_and_names_those_it_has() {
    let world = world();
    let cloud = FakeCloud::for_token("provider-token").offering("cx22", &["nbg1", "fsn1", "hel1"]);
    let connect =
        |region| block_on(world.clouds().connect(&cloud, CloudKind::Hetzner, region, "3", "provider-token"));
    let elsewhere = connect("fra1").unwrap_err();
    assert_eq!(
        elsewhere.to_string(),
        "`fra1` is not a region where hetzner makes Weft's servers (cx22): it has fsn1, hel1 and nbg1"
    );
    assert!(block_on(world.store.accounts(&world.team)).unwrap().is_empty(), "nothing is kept");
    assert_eq!(connect(" NBG1 ").unwrap().region, "nbg1", "as the provider names it");
    let nowhere = FakeCloud::for_token("provider-token").offering("cx22", &[]);
    let none = block_on(world.clouds().connect(&nowhere, CloudKind::Hetzner, "nbg1", "3", "provider-token"));
    assert!(none.unwrap_err().to_string().ends_with("it offers that size in no region just now"));
    let one = FakeCloud::for_token("provider-token").offering("cx22", &["fsn1"]);
    let only = block_on(world.clouds().connect(&one, CloudKind::Hetzner, "nbg1", "3", "provider-token"));
    assert!(only.unwrap_err().to_string().ends_with("(cx22): it has fsn1"));
}

#[test]
fn a_refused_token_says_what_token_to_make() {
    let world = world();
    let refused =
        block_on(world.clouds().connect(&world.cloud, CloudKind::DigitalOcean, "fra1", "3", "expired"));
    let said = refused.unwrap_err().to_string();
    assert!(
        said.starts_with("digitalocean refused the token: unauthorized. A personal access token"),
        "{said}"
    );
    assert!(said.contains("droplet:create"), "{said}");
}

#[test]
fn creates_a_server_that_installs_weft_on_its_first_boot() {
    let world = world();
    world.connect("2").unwrap();
    let (server, machine) =
        block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
            .unwrap();
    assert_eq!(machine.name, format!("weft-{}", server.id.as_str().replace('_', "-")));
    let boot = world.cloud.user_data(&machine.name).unwrap();
    assert!(boot.starts_with("#!/bin/bash") && boot.contains(&format!("WEFT_SERVER_ID={}\n", server.id)));
}

#[test]
fn tags_every_server_with_weft_and_the_teams_do_tag() {
    let world = world();
    block_on(world.clouds().connect(&world.cloud, CloudKind::DigitalOcean, "fra1", "2", "provider-token"))
        .unwrap();
    let (_, machine) =
        block_on(world.clouds().create_server(&world.cloud, CloudKind::DigitalOcean, &test_release(), None))
            .unwrap();
    assert_eq!(
        world.cloud.tags_of(&machine.name).unwrap(),
        ["weft".to_owned(), "weft-team-team_default".to_owned()]
    );
    assert_eq!(block_on(world.cloud.list("provider-token", CLOUD_TAG)).unwrap().len(), 1);
}

#[test]
fn stops_at_the_accounts_limit() {
    let world = world();
    world.connect("1").unwrap();
    let cloud = &world.cloud;
    block_on(world.clouds().create_server(cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    let second = block_on(world.clouds().create_server(cloud, CloudKind::Hetzner, &test_release(), None));
    assert_eq!(second.unwrap_err(), CloudError::AtLimit { kind: "hetzner", limit: 1 });
}

/// The store counts the team's servers again as it keeps one, so what a person was told a moment before is not taken for
/// true: nothing is asked of the provider, and it is said as the plan's refusal, not as the account's limit.
#[test]
fn makes_no_server_past_what_the_team_may_hold_without_a_plan() {
    let world = world();
    world.connect("9").unwrap();
    let cap = Some(ServerCap { most: 1, why: NeedsPlan::ThirdServer });
    let make =
        || block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), cap));
    let (first, _) = make().unwrap();
    assert_eq!(make().unwrap_err(), CloudError::NeedsPlan(NeedsPlan::ThirdServer));
    assert_eq!(block_on(world.store.servers(&world.team)).unwrap().len(), 1, "nothing is kept of it");
    block_on(world.clouds().destroy_server(&world.cloud, &first)).unwrap();
    make().unwrap();
}

#[test]
fn destroys_what_it_made_and_only_then_lets_the_account_go() {
    let world = world();
    world.connect("2").unwrap();
    let cloud = &world.cloud;
    let (server, _) =
        block_on(world.clouds().create_server(cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    let held = block_on(world.clouds().disconnect(CloudKind::Hetzner));
    assert_eq!(held, Err(CloudError::HasServers("hetzner")));
    block_on(world.clouds().destroy_server(cloud, &server)).unwrap();
    assert!(block_on(world.cloud.list("provider-token", CLOUD_TAG)).unwrap().is_empty());
    block_on(world.clouds().disconnect(CloudKind::Hetzner)).unwrap();
    assert!(block_on(world.clouds().accounts()).unwrap().is_empty());
}

#[test]
fn creates_nothing_without_a_connected_account() {
    let world = world();
    let refused =
        block_on(world.clouds().create_server(&world.cloud, CloudKind::Vultr, &test_release(), None));
    assert_eq!(refused.unwrap_err(), CloudError::NotConnected("vultr"));
}

#[test]
fn gives_back_its_place_under_the_limit_when_the_provider_refuses() {
    let world = world();
    world.connect("1").unwrap();
    // A provider that no longer takes the account's token: the create fails after the server was reserved.
    let revoked = FakeCloud::for_token("another-token");
    let refused = block_on(world.clouds().create_server(&revoked, CloudKind::Hetzner, &test_release(), None));
    assert!(matches!(refused, Err(CloudError::TokenRefused { kind: "hetzner", .. })), "{refused:?}");
    assert!(block_on(world.store.servers(&world.team)).unwrap().is_empty(), "nothing is kept of it");
    block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
}

#[test]
fn keeps_how_an_account_is_scaled_when_it_is_connected_again() {
    let world = world();
    world.connect("2").unwrap();
    block_on(world.clouds().set_scaling(CloudKind::Hetzner, ScalingMode::DryRun)).unwrap();
    let again = world.connect("4").unwrap();
    assert_eq!((again.max_servers, again.scaling), (4, ScalingMode::DryRun));
    let missing = block_on(world.clouds().set_scaling(CloudKind::Vultr, ScalingMode::Off));
    assert_eq!(missing, Err(CloudError::NotConnected("vultr")));
}

/// `specs/tla/ServerLifecycle.tla`, `must-fail-forget`: an answer lost after the provider made the machine.
#[test]
fn keeps_its_place_under_the_limit_when_the_providers_answer_is_lost() {
    let world = world();
    world.connect("1").unwrap();
    world.cloud.lose_next_answer();
    let lost =
        block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None));
    assert!(matches!(lost, Err(CloudError::Unanswered { .. })), "{lost:?}");
    let again =
        block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None));
    assert!(
        matches!(again, Err(CloudError::AtLimit { .. })),
        "the machine may exist: no second one {again:?}"
    );
    assert_eq!(block_on(world.cloud.list("provider-token", "weft")).unwrap().len(), 1);
}

#[test]
fn settles_a_lost_answer_by_asking_the_provider_what_it_holds() {
    let world = world();
    world.connect("2").unwrap();
    world.cloud.lose_next_answer();
    block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
        .unwrap_err();
    let rows = block_on(world.store.servers(&world.team)).unwrap();
    let early = block_on(world.clouds().settle(&world.cloud, CloudKind::Hetzner, &rows, &[])).unwrap();
    assert!(early.is_empty(), "a create may still be on its way: {early:?}");
    world.clock.advance(weft_domain::RESERVATION_SETTLES);
    let done = block_on(world.clouds().settle(&world.cloud, CloudKind::Hetzner, &rows, &[])).unwrap();
    assert!(done[0].starts_with("found srv_"), "{done:?}");
    let machine = &block_on(world.cloud.list("provider-token", "weft")).unwrap()[0];
    assert_eq!(
        block_on(world.store.servers(&world.team)).unwrap()[0].machine,
        Some(machine.id.clone()),
        "now it is the server it is"
    );
}

#[test]
fn frees_the_place_of_a_reservation_whose_machine_was_never_made() {
    let world = world();
    world.connect("1").unwrap();
    // A control plane that stopped after reserving, before asking the provider.
    let reserved = CloudServer {
        id: ServerId::parse("srv_half").unwrap(),
        team: world.team.clone(),
        kind: CloudKind::Hetzner,
        machine: None,
        region: "fra1".to_owned(),
        created_at: world.clock.now(),
        size: None,
        price: None,
    };
    let account = block_on(world.clouds().account(CloudKind::Hetzner)).unwrap().0;
    assert!(block_on(world.store.reserve(&account, reserved.clone(), None)).unwrap() == Reserved::Kept);
    world.clock.advance(weft_domain::RESERVATION_SETTLES);
    let done = block_on(world.clouds().settle(&world.cloud, CloudKind::Hetzner, &[reserved], &[])).unwrap();
    assert_eq!(done, ["freed srv_half's place: hetzner never made it"]);
    assert!(
        block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
            .is_ok()
    );
}

#[test]
fn opens_a_token_the_first_team_sealed_before_accounts_were_a_teams() {
    let world = world();
    world.connect("2").unwrap();
    let mut account = block_on(world.store.accounts(&world.team)).unwrap().remove(0);
    account.sealed_token = world.sealer.seal("provider-token", "cloud-token/hetzner");
    block_on(world.store.connect(account)).unwrap();
    assert!(
        block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
            .is_ok()
    );
}

/// `specs/tla/ServerLifecycle.tla`, `must-fail-crossteam`: one team's pass never settles nor destroys another's
/// servers. Its reservation is not in this team's account, so it would be freed as "not found" while its
/// machine runs in its own; its machine is not in this account either, so "destroying" it would only forget it.
#[test]
fn never_settles_nor_destroys_another_teams_server() {
    let world = world();
    world.connect("2").unwrap();
    let theirs = CloudServer {
        id: ServerId::parse("srv_theirs").unwrap(),
        team: TeamId::parse("team_other").unwrap(),
        kind: CloudKind::Hetzner,
        machine: None,
        region: "fra1".to_owned(),
        created_at: world.clock.now(),
        size: None,
        price: None,
    };
    let ours = block_on(world.store.accounts(&world.team)).unwrap().remove(0);
    let account = CloudAccount { team: theirs.team.clone(), ..ours };
    block_on(world.store.connect(account.clone())).unwrap();
    assert!(block_on(world.store.reserve(&account, theirs.clone(), None)).unwrap() == Reserved::Kept);
    world.clock.advance(weft_domain::RESERVATION_SETTLES);
    let done =
        block_on(world.clouds().settle(&world.cloud, CloudKind::Hetzner, std::slice::from_ref(&theirs), &[]))
            .unwrap();
    assert!(done.is_empty(), "{done:?}");
    let destroyed = block_on(world.clouds().destroy_server(&world.cloud, &theirs));
    assert_eq!(destroyed, Err(CloudError::NoSuchServer("srv_theirs".to_owned())));
    assert_eq!(block_on(world.store.servers(&theirs.team)).unwrap(), [theirs], "still theirs, still kept");
}

fn euros(amount: &str) -> MonthlyPrice {
    MonthlyPrice::from_decimal(amount, "EUR").unwrap()
}

#[test]
fn says_what_a_server_costs_when_the_account_is_connected() {
    let world = world();
    let account = world.connect("3").unwrap();
    assert_eq!(account.price, Some(euros("4.51")));
    assert_eq!(account.most_a_month(&[], account.max_servers).map(|p| p.words()).as_deref(), Some("€13.53"));
    let kept = block_on(world.store.accounts(&world.team)).unwrap().remove(0);
    assert_eq!(kept.price, Some(euros("4.51")));
}

#[test]
fn keeps_an_account_whose_provider_names_no_price() {
    let world = world();
    world.cloud.set_price(None);
    let account = world.connect("3").unwrap();
    assert_eq!((account.max_servers, account.price), (3, None));
}

#[test]
fn sets_a_limit_without_the_token_and_reads_the_price_again() {
    let world = world();
    world.connect("2").unwrap();
    world.cloud.set_price(Some(euros("5")));
    let account = block_on(world.clouds().set_limit(&world.cloud, CloudKind::Hetzner, "4")).unwrap();
    assert_eq!((account.max_servers, account.price.clone()), (4, Some(euros("5"))));
    assert_eq!(block_on(world.store.accounts(&world.team)).unwrap(), [account]);
    let unknown = block_on(world.clouds().set_limit(&world.cloud, CloudKind::Vultr, "4"));
    assert_eq!(unknown, Err(CloudError::NotConnected("vultr")));
    let nonsense = block_on(world.clouds().set_limit(&world.cloud, CloudKind::Hetzner, "0"));
    assert_eq!(nonsense, Err(CloudError::InvalidLimit("0".to_owned())));
}

#[test]
fn never_sets_a_limit_below_the_servers_it_runs() {
    let world = world();
    world.connect("3").unwrap();
    for _ in 0..2 {
        block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
            .unwrap();
    }
    let lowered = block_on(world.clouds().set_limit(&world.cloud, CloudKind::Hetzner, "1")).unwrap_err();
    assert_eq!(
        lowered.to_string(),
        "hetzner runs 2 of Weft's servers: set at least 2, or remove servers first"
    );
    assert_eq!(world.connect("1"), Err(lowered));
    assert_eq!(block_on(world.store.accounts(&world.team)).unwrap()[0].max_servers, 3);
    assert!(block_on(world.clouds().set_limit(&world.cloud, CloudKind::Hetzner, "2")).is_ok());
}

#[test]
fn says_how_to_raise_a_limit_it_is_at() {
    let world = world();
    world.connect("1").unwrap();
    block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    let held =
        block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None));
    let held = held.map(|_| ()).unwrap_err().to_string();
    assert!(held.ends_with("raise it with `weft clouds limit hetzner 3`"), "{held}");
}

/// A provider's own words that end a sentence ("Invalid API token.", as Vultr says it) end it once.
#[test]
fn ends_the_providers_words_once_before_saying_what_token_to_make() {
    let refusal =
        refused(CloudKind::Vultr, ProviderError::Refused("Invalid API token.".to_owned())).to_string();
    assert!(refusal.starts_with("vultr refused the token: Invalid API token. An API key"), "{refusal}");
    let refusal =
        refused(CloudKind::Hetzner, ProviderError::Refused("unable to authenticate".to_owned())).to_string();
    assert!(
        refusal.starts_with("hetzner refused the token: unable to authenticate. A Read & Write"),
        "{refusal}"
    );
}

#[path = "clouds_settling_tests.rs"]
mod settling;

#[path = "clouds_another_tests.rs"]
mod another;
