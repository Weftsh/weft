use weft_adapter_fakes::{FakeCloud, ManualClock, MemoryClouds, MemoryServers, SequentialIds, TestSealer};
use weft_domain::failover::lands;
use weft_domain::{AgentReport, CloudKind, ServerCapacity, ServerId, ServerLabel, TeamId, Timestamp};
use weft_ports::ServerStore;
use weft_testkit::block_on;

use super::*;

const TOKEN: &str = "provider-token";

/// A server made at `made_at` of `size` that reported `memory_mb`, or never called in.
type Made = (u64, Option<&'static str>, Option<u64>);

/// What a new server would have in a Hetzner account of `size`, in which `made` were: what is said, and how often the
/// provider was asked. It lists 4096 MB for `cx22`, the size Weft picks, and `token` opens the account.
fn new_server_mb(size: Option<&str>, token: &str, made: &[Made]) -> (Option<u64>, u32) {
    let (team, store, sealer) = (TeamId::first(), MemoryClouds::default(), TestSealer::default());
    let (ids, clock, cloud) = (SequentialIds::default(), ManualClock::at(5), FakeCloud::for_token(TOKEN));
    let clouds = Clouds { team: &team, store: &store, sealer: &sealer, ids: &ids, clock: &clock };
    block_on(clouds.connect(&cloud, CloudKind::Hetzner, "fra1", "3", TOKEN)).unwrap();
    let account = block_on(store.accounts(&team)).unwrap().remove(0);
    let account = CloudAccount { size: size.map(str::to_owned), ..account };
    let servers = made.iter().enumerate().map(|(n, (made_at, size, _))| CloudServer {
        id: id(n),
        team: team.clone(),
        kind: CloudKind::Hetzner,
        machine: None,
        region: "fra1".to_owned(),
        created_at: Timestamp::from_millis(*made_at),
        size: size.map(str::to_owned),
        price: None,
    });
    let servers: Vec<CloudServer> = servers.collect();
    let kept = MemoryServers::default();
    for (n, (_, _, memory_mb)) in made.iter().enumerate().filter(|(_, (_, _, memory_mb))| memory_mb.is_some())
    {
        let report = AgentReport::new("0.5.0", *memory_mb);
        block_on(kept.seen(&id(n), &team, &report, Timestamp::from_millis(5))).unwrap();
    }
    let records = block_on(kept.list(&team)).unwrap();
    cloud.renew_token(token);
    let before = cloud.asked_for_sizes();
    let said = block_on(clouds.new_server_mb(&cloud, &account, &servers, &records));
    (said, cloud.asked_for_sizes() - before)
}

fn id(n: usize) -> ServerId {
    ServerId::parse(&format!("srv_{n}")).unwrap()
}

#[test]
fn goes_by_what_the_newest_server_of_the_size_reported() {
    let cx22 = Some("cx22");
    for (made, why) in [
        (&[(1, cx22, Some(3800)), (2, cx22, Some(3900))][..], "the newest"),
        (&[(2, cx22, Some(3900)), (1, cx22, Some(3800))][..], "the newest, in whatever order"),
        (&[(1, cx22, Some(3900)), (2, cx22, None)][..], "not one that has not called in"),
        (&[(1, cx22, Some(3900)), (2, Some("cx32"), Some(7900))][..], "not one of another size"),
        (&[(1, cx22, Some(3900)), (2, None, Some(7900))][..], "not one whose size nobody kept"),
    ] {
        assert_eq!(new_server_mb(None, TOKEN, made), (Some(3900), 0), "{why}, and asks nobody");
    }
}

#[test]
fn goes_by_seven_eighths_of_what_the_provider_lists_until_one_has_reported() {
    let others = [(1, Some("cx32"), Some(7900)), (2, Some("cx22"), None)];
    assert_eq!(new_server_mb(None, TOKEN, &others), (Some(3584), 1));
}

#[test]
fn is_not_known_where_the_provider_does_not_say() {
    assert_eq!(new_server_mb(Some("cx99"), TOKEN, &[]), (None, 1), "it lists no such size");
    assert_eq!(new_server_mb(None, "another-token", &[]), (None, 1), "it refuses to answer");
}

/// What the next failover pass does once the server is there.
#[test]
fn a_failed_servers_app_would_take_what_the_failover_gives_it() {
    for environment in [EnvTarget::Production, EnvTarget::Preview] {
        for memory_mb in [128, 256, 512, 2048] {
            for size_mb in [127, 128, 255, 256, 511, 512, 2047, 2048, 4096] {
                let empty = ServerCapacity {
                    id: id(1),
                    labels: ServerLabel::every(),
                    online: true,
                    memory_total_mb: size_mb,
                    memory_reserved_mb: 0,
                    takes_memory: true,
                };
                let given = lands(environment, memory_mb, &[empty]).ok().map(|(_, mb)| mb);
                let counted = memory_on_new(environment, memory_mb, true, Some(size_mb));
                assert_eq!(counted, given, "{environment:?} with {memory_mb} MB on {size_mb}");
            }
        }
    }
}

/// What the next server would have of a team with an account of each of `accounts`, treated so, in each of which one
/// server reported this much; and how often a provider was asked, which is only `asked` where it is given.
fn next_server(
    accounts: &[(CloudKind, ScalingMode, Option<u64>)],
    asked: bool,
) -> (Option<NewServerMemory>, u32) {
    let (team, store, sealer) = (TeamId::first(), MemoryClouds::default(), TestSealer::default());
    let (ids, clock, cloud) = (SequentialIds::default(), ManualClock::at(5), FakeCloud::for_token(TOKEN));
    let clouds = Clouds { team: &team, store: &store, sealer: &sealer, ids: &ids, clock: &clock };
    let kept = MemoryServers::default();
    for (n, (kind, scaling, memory_mb)) in accounts.iter().enumerate() {
        let account = block_on(clouds.connect(&cloud, *kind, "fra1", "3", TOKEN)).unwrap();
        block_on(clouds.set_scaling(*kind, *scaling)).unwrap();
        if memory_mb.is_some() {
            let made = CloudServer {
                id: id(n),
                team: team.clone(),
                kind: *kind,
                machine: None,
                region: "fra1".to_owned(),
                created_at: Timestamp::from_millis(1),
                size: Some(kind.size().to_owned()),
                price: None,
            };
            block_on(store.reserve(&account, made, None)).unwrap();
            let report = AgentReport::new("0.5.0", *memory_mb);
            block_on(kept.seen(&id(n), &team, &report, Timestamp::from_millis(5))).unwrap();
        }
    }
    let records = block_on(kept.list(&team)).unwrap();
    let to = WhereTo::among(&[], records, Vec::new(), Vec::new(), &[], Timestamp::from_millis(5));
    let before = cloud.asked_for_sizes();
    let said = block_on(clouds.next_server(&to, |_| asked.then_some(&cloud))).unwrap();
    (said, cloud.asked_for_sizes() - before)
}

#[test]
fn the_next_server_is_one_of_the_first_account_the_autoscaler_scales() {
    use CloudKind::{DigitalOcean, Hetzner};
    use ScalingMode::{DryRun, Off, On};
    for (first, second, reported) in
        [(On, On, Some(1900)), (DryRun, On, Some(1900)), (Off, On, Some(3900)), (Off, Off, None)]
    {
        let accounts = [(DigitalOcean, first, Some(1900)), (Hetzner, second, Some(3900))];
        let said = (reported.map(NewServerMemory::Reported), 0);
        assert_eq!(next_server(&accounts, true), said, "{first:?}, {second:?}");
    }
    assert_eq!(next_server(&[], true), (None, 0), "no account");
}

#[test]
fn a_provider_is_asked_for_the_next_servers_size_only_where_one_is_given() {
    let accounts = [(CloudKind::Hetzner, ScalingMode::On, None)];
    assert_eq!(next_server(&accounts, true), (Some(NewServerMemory::Listed(3584)), 1));
    assert_eq!(next_server(&accounts, false), (None, 0));
}
