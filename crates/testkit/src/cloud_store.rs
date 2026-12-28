//! The `CloudStore` contract: `weft_testkit::cloud_store_contract!((store, guard))`.

use weft_domain::{
    CloudAccount, CloudKind, CloudServer, MachineId, MonthlyPrice, NeedsPlan, ScalingMode, ServerCap,
    ServerId, TeamId, Timestamp,
};
use weft_ports::{CloudStore, Disconnected, LimitSet, Reserved};

pub use super::cloud_store_replaced::*;

pub(super) fn ours() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

pub(super) fn theirs() -> TeamId {
    TeamId::parse("team_b").unwrap()
}

fn account(kind: CloudKind, region: &str) -> CloudAccount {
    CloudAccount {
        team: ours(),
        kind,
        region: region.to_owned(),
        max_servers: 3,
        scaling: ScalingMode::On,
        sealed_token: vec![9, 8, 7, 255],
        created_at: Timestamp::from_millis(5),
        price: MonthlyPrice::from_decimal("4.51", "EUR"),
        size: None,
    }
}

/// `kind`'s account with room for `max` servers.
pub(super) fn allowing(kind: CloudKind, max: u32) -> CloudAccount {
    CloudAccount { max_servers: max, ..account(kind, "fra1") }
}

pub(super) fn server(id: &str, kind: CloudKind) -> CloudServer {
    CloudServer {
        id: ServerId::parse(id).unwrap(),
        team: ours(),
        kind,
        machine: MachineId::parse(&format!("m-{id}")).ok(),
        region: "fra1".to_owned(),
        created_at: Timestamp::from_millis(6),
        size: Some("cx22".to_owned()),
        price: MonthlyPrice::from_decimal("4.51", "EUR"),
    }
}

pub(super) fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

/// Whether `server` found a place, for a team held to no number of servers.
pub(super) async fn reserved(store: &impl CloudStore, server: CloudServer) -> bool {
    reserve(store, server, None).await == Reserved::Kept
}

/// What became of a place asked for `server` in its team's account as it is now; `allowing`'s, where there is none.
async fn reserve(store: &impl CloudStore, server: CloudServer, cap: Option<ServerCap>) -> Reserved {
    let accounts = store.accounts(&server.team).await.unwrap();
    let read = accounts.into_iter().find(|account| account.kind == server.kind);
    store.reserve(&read.unwrap_or_else(|| allowing(server.kind, 3)), server, cap).await.unwrap()
}

pub async fn keeps_one_account_per_provider(store: &impl CloudStore) {
    store.connect(account(CloudKind::Vultr, "ams")).await.unwrap();
    store.connect(account(CloudKind::DigitalOcean, "nyc3")).await.unwrap();
    store.connect(account(CloudKind::DigitalOcean, "fra1")).await.unwrap();
    let accounts = store.accounts(&ours()).await.unwrap();
    assert_eq!(accounts, [account(CloudKind::DigitalOcean, "fra1"), account(CloudKind::Vultr, "ams")]);
    assert_eq!(store.disconnect(&ours(), CloudKind::Vultr).await.unwrap(), Disconnected::Done);
    assert_eq!(store.disconnect(&ours(), CloudKind::Vultr).await.unwrap(), Disconnected::NoAccount);
    assert_eq!(store.accounts(&ours()).await.unwrap().len(), 1);
}

pub async fn keeps_the_servers_it_created_until_forgotten(store: &impl CloudStore) {
    store.created(server("srv_b", CloudKind::Hetzner)).await.unwrap();
    store.created(server("srv_a", CloudKind::Hetzner)).await.unwrap();
    let ids: Vec<String> = store.servers(&ours()).await.unwrap().iter().map(|s| s.id.to_string()).collect();
    assert_eq!(ids, ["srv_a", "srv_b"]);
    assert_eq!(store.servers(&ours()).await.unwrap()[0], server("srv_a", CloudKind::Hetzner));
    assert!(store.forget(&ours(), &id("srv_a")).await.unwrap());
    assert!(!store.forget(&ours(), &id("srv_a")).await.unwrap());
    assert_eq!(store.servers(&ours()).await.unwrap().len(), 1);
}

/// Two creates at once (a person and the autoscaler, or two control planes) each reserve before calling the
/// provider: only as many as the limit allows are kept (`Autoscaler.tla`'s `NeverOverMax`).
pub async fn reserves_a_server_only_while_under_the_accounts_limit(store: &impl CloudStore) {
    assert!(!reserved(store, server("srv_z", CloudKind::Hetzner)).await, "no account, no room");
    store.connect(allowing(CloudKind::Hetzner, 2)).await.unwrap();
    store.connect(allowing(CloudKind::Vultr, 2)).await.unwrap();
    let mut pending = server("srv_a", CloudKind::Hetzner);
    pending.machine = None;
    assert!(reserved(store, pending.clone()).await);
    assert!(reserved(store, server("srv_b", CloudKind::Hetzner)).await);
    assert!(!reserved(store, server("srv_c", CloudKind::Hetzner)).await, "at the limit");
    assert!(reserved(store, server("srv_d", CloudKind::Vultr)).await, "each account has its own");
    store.created(server("srv_a", CloudKind::Hetzner)).await.unwrap();
    let servers = store.servers(&ours()).await.unwrap();
    let machines: Vec<&str> = servers.iter().filter_map(|s| Some(s.machine.as_ref()?.as_str())).collect();
    assert_eq!(machines, ["m-srv_a", "m-srv_b", "m-srv_d"], "the reserved one got its provider's id");
}

/// A server kept in an account nobody holds the token of is billed until a person finds it: the store itself refuses,
/// whatever its caller read before, and each server kept, one only reserved too, counts (`specs/tla/CloudLimit.tla`).
pub async fn forgets_no_account_a_server_is_kept_in(store: &impl CloudStore) {
    store.connect(allowing(CloudKind::Hetzner, 2)).await.unwrap();
    store.connect(allowing(CloudKind::Vultr, 2)).await.unwrap();
    store.connect(CloudAccount { team: theirs(), ..allowing(CloudKind::Hetzner, 2) }).await.unwrap();
    let pending = CloudServer { machine: None, ..server("srv_a", CloudKind::Hetzner) };
    assert!(self::reserved(store, pending).await);
    let refused = store.disconnect(&ours(), CloudKind::Hetzner).await.unwrap();
    assert_eq!(refused, Disconnected::HasServers, "srv_a's machine may be billed there");
    assert_eq!(store.accounts(&ours()).await.unwrap().len(), 2);
    let others = [
        store.disconnect(&ours(), CloudKind::Vultr).await.unwrap(),
        store.disconnect(&theirs(), CloudKind::Hetzner).await.unwrap(),
    ];
    assert_eq!(others, [Disconnected::Done; 2], "it is in neither of these");
    assert!(store.forget(&ours(), &id("srv_a")).await.unwrap());
    assert_eq!(store.disconnect(&ours(), CloudKind::Hetzner).await.unwrap(), Disconnected::Done);
    let late = reserved(store, server("srv_b", CloudKind::Hetzner)).await;
    assert!(!late, "nor is one reserved in an account that went");
}

/// A limit is never set below the servers kept, by `set_limit` or by connecting again (`specs/tla/CloudLimit.tla`).
pub async fn sets_a_limit_never_below_the_servers_kept(store: &impl CloudStore) {
    store.connect(allowing(CloudKind::Hetzner, 3)).await.unwrap();
    assert!(reserved(store, server("srv_a", CloudKind::Hetzner)).await);
    assert!(reserved(store, server("srv_b", CloudKind::Hetzner)).await);
    let euros = MonthlyPrice::from_decimal("5.00", "EUR");
    let lower = store.set_limit(&allowing(CloudKind::Hetzner, 3), 1, euros.clone()).await.unwrap();
    assert_eq!(lower, LimitSet::BelowServers(2));
    assert_eq!(store.connect(allowing(CloudKind::Hetzner, 1)).await.unwrap(), LimitSet::BelowServers(2));
    assert_eq!(store.accounts(&ours()).await.unwrap(), [allowing(CloudKind::Hetzner, 3)], "nothing changed");
    assert_eq!(
        store.set_limit(&allowing(CloudKind::Hetzner, 3), 2, euros.clone()).await.unwrap(),
        LimitSet::Set
    );
    let set = CloudAccount { price: euros, ..allowing(CloudKind::Hetzner, 2) };
    assert_eq!(store.accounts(&ours()).await.unwrap(), [set]);
}

/// A reservation weighs the limit as it stands, not one read before; and only an account that is there, the team's
/// own, has its limit set.
pub async fn reserves_under_the_limit_as_it_stands(store: &impl CloudStore) {
    store.connect(allowing(CloudKind::Hetzner, 3)).await.unwrap();
    assert!(reserved(store, server("srv_a", CloudKind::Hetzner)).await);
    assert!(reserved(store, server("srv_b", CloudKind::Hetzner)).await);
    assert_eq!(store.set_limit(&allowing(CloudKind::Hetzner, 3), 2, None).await.unwrap(), LimitSet::Set);
    assert!(!reserved(store, server("srv_c", CloudKind::Hetzner)).await, "the new limit holds at once");
    assert_eq!(store.set_limit(&allowing(CloudKind::Hetzner, 3), 4, None).await.unwrap(), LimitSet::Set);
    assert_eq!(store.accounts(&ours()).await.unwrap()[0].price, None, "a price the provider did not give");
    assert!(reserved(store, server("srv_c", CloudKind::Hetzner)).await);
    let elsewhere = store.set_limit(&allowing(CloudKind::Vultr, 3), 4, None).await.unwrap();
    assert_eq!(elsewhere, LimitSet::NoAccount);
    let theirs_too = store
        .set_limit(&CloudAccount { team: theirs(), ..allowing(CloudKind::Hetzner, 3) }, 4, None)
        .await
        .unwrap();
    assert_eq!(theirs_too, LimitSet::NoAccount, "another team's limit is theirs to set");
}

/// A team held to a number of servers without a plan (decision 0087) keeps that many whatever its accounts allow, and
/// is told why; another team's servers do not count, one forgotten frees its place, and a team on a plan is held to
/// none.
pub async fn reserves_no_server_past_what_its_team_may_hold(store: &impl CloudStore) {
    let cap = Some(ServerCap { most: 2, why: NeedsPlan::ThirdServer });
    store.connect(allowing(CloudKind::Hetzner, 9)).await.unwrap();
    store.connect(allowing(CloudKind::Vultr, 9)).await.unwrap();
    store.connect(CloudAccount { team: theirs(), ..allowing(CloudKind::Hetzner, 9) }).await.unwrap();
    let their_server = CloudServer { team: theirs(), ..server("srv_t", CloudKind::Hetzner) };
    assert_eq!(reserve(store, their_server, cap).await, Reserved::Kept);
    assert_eq!(reserve(store, server("srv_a", CloudKind::Hetzner), cap).await, Reserved::Kept);
    assert_eq!(reserve(store, server("srv_b", CloudKind::Vultr), cap).await, Reserved::Kept);
    let third = || server("srv_c", CloudKind::Hetzner);
    let refused = Reserved::NeedsPlan(NeedsPlan::ThirdServer);
    assert_eq!(reserve(store, third(), cap).await, refused, "across the team's accounts");
    assert_eq!(store.servers(&ours()).await.unwrap().len(), 2, "a refused one is not kept");
    assert!(store.forget(&ours(), &id("srv_b")).await.unwrap());
    assert_eq!(reserve(store, third(), cap).await, Reserved::Kept, "a place was freed");
    assert!(reserved(store, server("srv_d", CloudKind::Hetzner)).await, "a team on a plan has no cap");
}

pub async fn changes_an_accounts_scaling_mode(store: &impl CloudStore) {
    store.connect(account(CloudKind::Hetzner, "fsn1")).await.unwrap();
    assert!(store.set_scaling(&ours(), CloudKind::Hetzner, ScalingMode::DryRun).await.unwrap());
    assert_eq!(store.accounts(&ours()).await.unwrap()[0].scaling, ScalingMode::DryRun);
    assert!(
        !store.set_scaling(&ours(), CloudKind::Vultr, ScalingMode::Off).await.unwrap(),
        "no such account"
    );
}

/// Each team connects its own account with a provider: another team never lists, changes nor disconnects it.
pub async fn keeps_each_teams_accounts_apart(store: &impl CloudStore) {
    store.connect(account(CloudKind::Hetzner, "fsn1")).await.unwrap();
    store.connect(CloudAccount { team: theirs(), ..account(CloudKind::Hetzner, "nbg1") }).await.unwrap();
    assert_eq!(store.accounts(&ours()).await.unwrap(), [account(CloudKind::Hetzner, "fsn1")]);
    assert_eq!(store.accounts(&theirs()).await.unwrap()[0].region, "nbg1");
    assert_eq!(store.teams().await.unwrap(), [ours(), theirs()]);
    assert!(store.set_scaling(&theirs(), CloudKind::Hetzner, ScalingMode::Off).await.unwrap());
    assert_eq!(store.accounts(&ours()).await.unwrap()[0].scaling, ScalingMode::On, "only theirs changed");
    assert_eq!(store.disconnect(&theirs(), CloudKind::Hetzner).await.unwrap(), Disconnected::Done);
    assert_eq!(store.accounts(&ours()).await.unwrap().len(), 1, "ours is still connected");
    assert_eq!(store.teams().await.unwrap(), [ours()]);
}

/// The accounts of many teams at once are what each asked team's own read answers, and no other team's.
pub async fn lists_the_accounts_of_the_teams_asked_for(store: &impl CloudStore) {
    let of = |team: &str, kind, region| CloudAccount {
        team: TeamId::parse(team).unwrap(),
        sealed_token: format!("sealed for {team}").into_bytes(),
        ..account(kind, region)
    };
    for kept in [
        of("team_c", CloudKind::Vultr, "ams"),
        of("team_c", CloudKind::DigitalOcean, "nyc3"),
        of("team_b", CloudKind::Hetzner, "nbg1"),
        of("team_a", CloudKind::Hetzner, "fsn1"),
    ] {
        store.connect(kept).await.unwrap();
    }
    let teams = |asked: &[&str]| asked.iter().map(|t| TeamId::parse(t).unwrap()).collect::<Vec<_>>();
    let mut one_by_one = store.accounts(&ours()).await.unwrap();
    one_by_one.extend(store.accounts(&teams(&["team_c"])[0]).await.unwrap());
    assert_eq!(one_by_one.len(), 3, "one of team_a's and two of team_c's");
    let asked = teams(&["team_c", "team_a", "team_none", "team_c"]);
    assert_eq!(
        store.accounts_of(&asked).await.unwrap(),
        one_by_one,
        "by team, each once, and none of team_b's"
    );
    assert_eq!(store.accounts_of(&teams(&["team_none"])).await.unwrap(), [], "a team without one has none");
    assert_eq!(store.accounts_of(&[]).await.unwrap(), [], "no team asked for is no account");
}

/// A team's servers are its own: another team never counts them under its limit, lists, changes nor forgets
/// them (`specs/tla/ServerLifecycle.tla`, `must-fail-crossteam`).
pub async fn keeps_each_teams_servers_apart(store: &impl CloudStore) {
    store.connect(allowing(CloudKind::Hetzner, 1)).await.unwrap();
    store.connect(CloudAccount { team: theirs(), ..allowing(CloudKind::Hetzner, 1) }).await.unwrap();
    assert!(reserved(store, server("srv_a", CloudKind::Hetzner)).await);
    let their_server = CloudServer { team: theirs(), ..server("srv_b", CloudKind::Hetzner) };
    assert!(reserved(store, their_server.clone()).await, "ours is not under their limit");
    assert_eq!(store.servers(&theirs()).await.unwrap(), std::slice::from_ref(&their_server));
    let machine = MachineId::parse("m-theirs").ok();
    let taken = CloudServer { team: theirs(), machine, ..server("srv_a", CloudKind::Hetzner) };
    store.created(taken).await.unwrap();
    assert_eq!(
        store.servers(&ours()).await.unwrap(),
        [server("srv_a", CloudKind::Hetzner)],
        "ours is unchanged"
    );
    assert!(!store.forget(&theirs(), &id("srv_a")).await.unwrap());
    assert!(!store.forget(&ours(), &id("srv_b")).await.unwrap());
    assert_eq!(store.servers(&theirs()).await.unwrap(), [their_server]);
}

/// The servers made for many teams at once are what each asked team's own read answers, and no other team's. The ids
/// stand across the teams, so an order by id alone is another one.
pub async fn lists_the_servers_made_for_the_teams_asked_for(store: &impl CloudStore) {
    let team = |of: &str| TeamId::parse(of).unwrap();
    for (id, of) in [("srv_d", "team_a"), ("srv_c", "team_b"), ("srv_b", "team_a"), ("srv_a", "team_c")] {
        let made = CloudServer { team: team(of), ..server(id, CloudKind::Hetzner) };
        store.created(made).await.unwrap();
    }
    let mut one_by_one = store.servers(&ours()).await.unwrap();
    one_by_one.extend(store.servers(&team("team_c")).await.unwrap());
    let ids: Vec<&str> = one_by_one.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["srv_b", "srv_d", "srv_a"]);
    let read = store.servers_of(&["team_c", "team_a", "team_none", "team_c"].map(team)).await.unwrap();
    assert_eq!(read, one_by_one, "by team, each once, and none of team_b's");
    assert_eq!(store.servers_of(&[team("team_none")]).await.unwrap(), [], "a team without one has none");
    assert_eq!(store.servers_of(&[]).await.unwrap(), [], "no team asked for is no server");
}

/// The size picked for an account is kept, with what a server of it costs, and only for the team's own account.
pub async fn keeps_the_size_picked_for_an_account(store: &impl CloudStore) {
    store.connect(allowing(CloudKind::Hetzner, 3)).await.unwrap();
    assert_eq!(store.accounts(&ours()).await.unwrap()[0].size, None, "none picked: the size Weft picks");
    let euros = MonthlyPrice::from_decimal("8.49", "EUR");
    assert!(
        store
            .set_size(&allowing(CloudKind::Hetzner, 3), Some("cx32".to_owned()), euros.clone())
            .await
            .unwrap()
    );
    let kept = store.accounts(&ours()).await.unwrap().remove(0);
    assert_eq!(
        (kept.size.clone(), kept.size().to_owned(), kept.price.clone()),
        (Some("cx32".to_owned()), "cx32".to_owned(), euros)
    );
    // Connecting again with another size keeps what it is given.
    store
        .connect(CloudAccount { size: Some("cx42".to_owned()), ..allowing(CloudKind::Hetzner, 3) })
        .await
        .unwrap();
    assert_eq!(store.accounts(&ours()).await.unwrap()[0].size(), "cx42");
    assert!(store.set_size(&allowing(CloudKind::Hetzner, 3), None, None).await.unwrap());
    assert_eq!(store.accounts(&ours()).await.unwrap()[0].size(), "cx22", "back to the size Weft picks");
    refuses_another_team_or_provider(store).await;
}

/// A price asked of the provider for one size, or in one region, never becomes another's, whatever is changed while the
/// provider answers: what the account costs a month at most would read as less than it is billed.
pub async fn keeps_a_price_to_the_size_and_region_it_was_asked_for(store: &impl CloudStore) {
    let euros = |amount| MonthlyPrice::from_decimal(amount, "EUR");
    let read = allowing(CloudKind::Hetzner, 3);
    store.connect(read.clone()).await.unwrap();
    assert!(store.set_size(&read, Some("cx42".to_owned()), euros("16.49")).await.unwrap());
    assert_eq!(store.set_limit(&read, 5, euros("4.51")).await.unwrap(), LimitSet::Set, "the limit is");
    let larger = store.accounts(&ours()).await.unwrap().remove(0);
    assert_eq!((larger.max_servers, larger.size(), &larger.price), (5, "cx42", &euros("16.49")));
    assert_eq!(store.set_limit(&larger, 5, euros("17.49")).await.unwrap(), LimitSet::Set);
    assert_eq!(store.accounts(&ours()).await.unwrap()[0].price, euros("17.49"), "read for the size it is");

    store.connect(CloudAccount { region: "ash".to_owned(), ..larger.clone() }).await.unwrap();
    assert!(!store.set_size(&larger, None, euros("4.51")).await.unwrap(), "looked for where it is no more");
    assert_eq!(store.set_limit(&larger, 4, euros("4.51")).await.unwrap(), LimitSet::Set);
    let moved = store.accounts(&ours()).await.unwrap().remove(0);
    assert_eq!((moved.max_servers, moved.size(), moved.price.clone()), (4, "cx42", euros("16.49")));
}

async fn refuses_another_team_or_provider(store: &impl CloudStore) {
    assert!(
        !store
            .set_size(
                &CloudAccount { team: theirs(), ..allowing(CloudKind::Hetzner, 3) },
                Some("cx32".to_owned()),
                None
            )
            .await
            .unwrap()
    );
    assert!(
        !store.set_size(&allowing(CloudKind::Vultr, 3), Some("vc2-4c-8gb".to_owned()), None).await.unwrap()
    );
    assert_eq!(
        store.accounts(&ours()).await.unwrap()[0].size,
        None,
        "another team's change is not this one's"
    );
}

#[macro_export]
macro_rules! cloud_store_contract {
    (async $make:expr, $run:path) => {
        mod cloud_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(cloud_store; async $make, $run;
                keeps_one_account_per_provider,
                keeps_the_servers_it_created_until_forgotten,
                reserves_a_server_only_while_under_the_accounts_limit,
                forgets_no_account_a_server_is_kept_in,
                reserves_no_server_in_an_account_replaced_since_it_was_read,
                reserves_a_server_in_an_account_changed_without_its_token,
                connects_no_account_over_a_server_it_was_not_checked_against,
                sets_a_limit_never_below_the_servers_kept,
                reserves_under_the_limit_as_it_stands,
                reserves_no_server_past_what_its_team_may_hold,
                changes_an_accounts_scaling_mode,
                keeps_the_size_picked_for_an_account,
                keeps_a_price_to_the_size_and_region_it_was_asked_for,
                keeps_each_teams_accounts_apart,
                lists_the_accounts_of_the_teams_asked_for, lists_the_servers_made_for_the_teams_asked_for,
                keeps_each_teams_servers_apart);
        }
    };
    ($make:expr) => {
        mod cloud_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(cloud_store; sync $make;
                keeps_one_account_per_provider,
                keeps_the_servers_it_created_until_forgotten,
                reserves_a_server_only_while_under_the_accounts_limit,
                forgets_no_account_a_server_is_kept_in,
                reserves_no_server_in_an_account_replaced_since_it_was_read,
                reserves_a_server_in_an_account_changed_without_its_token,
                connects_no_account_over_a_server_it_was_not_checked_against,
                sets_a_limit_never_below_the_servers_kept,
                reserves_under_the_limit_as_it_stands,
                reserves_no_server_past_what_its_team_may_hold,
                changes_an_accounts_scaling_mode,
                keeps_the_size_picked_for_an_account,
                keeps_a_price_to_the_size_and_region_it_was_asked_for,
                keeps_each_teams_accounts_apart,
                lists_the_accounts_of_the_teams_asked_for, lists_the_servers_made_for_the_teams_asked_for,
                keeps_each_teams_servers_apart);
        }
    };
}
