//! Another account connected in the place of one while Weft makes a server in it (`specs/tla/ServerLifecycle.tla`,
//! `must-fail-stale` and `must-fail-unchecked`): the machine was made with the first one's token, the account Weft holds
//! by then does not show it, and it went on being billed with nobody told (#1721).

use std::sync::Mutex;

use weft_adapter_fakes::{
    CloudAccounts, MemoryActivity, MemoryDeployments, MemoryDomains, MemoryJobs, MemoryMetrics,
    MemoryProjects, MemoryServers,
};
use weft_domain::{AgentReport, EnvTarget, Placement, ProjectId, ScalingPolicy, Timestamp};
use weft_ports::ServerStore as _;

use super::*;
use crate::autoscaling::Autoscaling;
use crate::only_builds::InBucket;

const HETZNER: CloudKind = CloudKind::Hetzner;

/// Something done by another request the first time one asks for an id or for the time, and nothing after: a create asks
/// for its server's id between reading the token and reserving its place, and a connect for the time between reading the
/// servers it checks and keeping the account.
struct Meanwhile<'a> {
    world: &'a World,
    act: Mutex<Option<Box<dyn FnOnce() + Send + 'a>>>,
}

impl<'a> Meanwhile<'a> {
    fn new(world: &'a World, act: impl FnOnce() + Send + 'a) -> Self {
        Self { world, act: Mutex::new(Some(Box::new(act))) }
    }

    fn acts(&self) {
        let act = self.act.lock().unwrap().take();
        if let Some(act) = act {
            act();
        }
    }
}

impl Ids for Meanwhile<'_> {
    fn next(&self, prefix: &str) -> String {
        self.acts();
        self.world.ids.next(prefix)
    }
}

impl Clock for Meanwhile<'_> {
    fn now(&self) -> Timestamp {
        self.acts();
        self.world.clock.now()
    }
}

/// Another project of the same person's, in another region and at another price.
fn another() -> FakeCloud {
    let other = FakeCloud::for_token("other-token").numbered_after(100).offering("cx22", &["nbg1"]);
    other.set_price(Some(euros("6.00")));
    other
}

impl World {
    /// Connects the other account in the place of the one that is there, disconnected first where `leaving` it.
    fn replace(&self, other: &FakeCloud, leaving: bool) {
        let both = CloudAccounts(vec![&self.cloud, other]);
        if leaving {
            block_on(self.clouds().disconnect(HETZNER)).unwrap();
        }
        block_on(self.clouds().connect(&both, HETZNER, "nbg1", "4", "other-token")).unwrap();
    }

    /// Makes a server with whichever account is connected, while another request does `act`.
    fn make_while(
        &self,
        other: &FakeCloud,
        act: impl FnOnce() + Send,
    ) -> Result<(CloudServer, Machine), CloudError> {
        let ids = Meanwhile::new(self, act);
        let clouds = Clouds {
            team: &self.team,
            store: &self.store,
            sealer: &self.sealer,
            ids: &ids,
            clock: &self.clock,
        };
        let both = CloudAccounts(vec![&self.cloud, other]);
        block_on(clouds.create_server(&both, HETZNER, &test_release(), None))
    }

    /// Connects the other account, while another request does `act`.
    fn connect_while(
        &self,
        other: &FakeCloud,
        leave_servers: bool,
        act: impl FnOnce() + Send,
    ) -> Result<CloudAccount, CloudError> {
        let clock = Meanwhile::new(self, act);
        let clouds = Clouds {
            team: &self.team,
            store: &self.store,
            sealer: &self.sealer,
            ids: &self.ids,
            clock: &clock,
        };
        let both = CloudAccounts(vec![&self.cloud, other]);
        let asked = AccountAsked {
            region: "nbg1",
            max_servers: "4",
            token: "other-token",
            size: None,
            leave_servers,
        };
        let offered = block_on(clouds.offered(&both, HETZNER, &asked)).unwrap();
        block_on(clouds.connect_as(&both, HETZNER, &asked, offered, &[]))
    }

    fn kept(&self) -> Vec<CloudServer> {
        block_on(self.store.servers(&self.team)).unwrap()
    }
}

fn machines(cloud: &FakeCloud, token: &str) -> usize {
    block_on(cloud.list(token, CLOUD_TAG)).unwrap().len()
}

/// Refused as something that passes: it says to try again.
fn passes<T: std::fmt::Debug>(refused: &Result<T, CloudError>) {
    assert!(
        matches!(refused, Err(CloudError::Unavailable(why)) if why.ends_with("try again")),
        "{refused:?}"
    );
}

#[test]
fn makes_no_server_with_the_token_of_an_account_replaced_since_it_was_read() {
    for leaving in [false, true] {
        let (world, other) = (world(), another());
        world.connect("2").unwrap();
        passes(&world.make_while(&other, || world.replace(&other, leaving)));
        let made = (machines(&world.cloud, "provider-token"), machines(&other, "other-token"));
        assert_eq!(
            (made, world.kept().len()),
            ((0, 0), 0),
            "no machine, and no place held (left: {leaving})"
        );
        // Tried again, it is made in the account Weft holds, and kept as what it is there.
        let (server, _) = world.make_while(&other, || {}).unwrap();
        assert_eq!((server.region.as_str(), server.price), ("nbg1", Some(euros("6.00"))));
        let made = (machines(&world.cloud, "provider-token"), machines(&other, "other-token"));
        assert_eq!(made, (0, 1));
    }
}

#[test]
fn connects_no_account_in_the_place_of_one_a_server_is_begun_in_since_it_was_checked() {
    let (world, other) = (world(), another());
    let before = world.connect("2").unwrap();
    passes(&world.connect_while(&other, false, || {
        world.make_while(&other, || {}).unwrap();
    }));
    assert_eq!(block_on(world.store.accounts(&world.team)).unwrap(), [before], "the account is as it was");
    let made = world.kept().remove(0);
    block_on(world.clouds().destroy_server(&world.cloud, &made)).unwrap();
    assert_eq!(machines(&world.cloud, "provider-token"), 0, "its token removes what was made in it");
    world.connect_while(&other, false, || {}).unwrap();
}

/// A person who leaves what is there leaves what is begun there too; what is begun after is made in the new account.
#[test]
fn an_account_connected_all_the_same_is_not_held_up_by_a_server_begun_before_it() {
    let (world, other) = (world(), another());
    world.connect("2").unwrap();
    let connected = world.connect_while(&other, true, || {
        world.make_while(&other, || {}).unwrap();
    });
    assert_eq!(connected.unwrap().region, "nbg1");
    assert_eq!(machines(&world.cloud, "provider-token"), 1);
    world.make_while(&other, || {}).unwrap();
    assert_eq!((machines(&world.cloud, "provider-token"), machines(&other, "other-token")), (1, 1));
}

#[test]
fn makes_a_server_though_the_accounts_limit_or_scaling_changed_meanwhile() {
    let (world, other) = (world(), another());
    world.connect("1").unwrap();
    let changed = world.make_while(&other, || {
        block_on(world.clouds().set_limit(&world.cloud, HETZNER, "3")).unwrap();
        block_on(world.clouds().set_scaling(HETZNER, ScalingMode::DryRun)).unwrap();
    });
    assert!(changed.is_ok(), "{changed:?}");
}

#[test]
fn the_autoscaler_makes_its_server_at_a_later_look_in_the_account_that_took_the_place() {
    let (world, other) = (world(), another());
    world.connect("2").unwrap();
    let (servers, activity) = (MemoryServers::default(), MemoryActivity::default());
    let own = ServerId::parse("srv_own").unwrap();
    let calls_in = || {
        let report = AgentReport::new("0.1.0", Some(1024));
        block_on(servers.seen(&own, &world.team, &report, world.clock.now())).unwrap();
    };
    calls_in();
    let full = Placement {
        project: ProjectId::parse("prj_1").unwrap(),
        environment: EnvTarget::Production,
        server: own.clone(),
        memory_mb: 1000,
        placed_at: world.clock.now(),
    };
    block_on(servers.place_regardless(full)).unwrap();
    let ids = Meanwhile::new(&world, || world.replace(&other, false));
    let autoscaling = Autoscaling {
        team: &world.team,
        servers: &servers,
        clouds: &world.store,
        jobs: &MemoryJobs::default(),
        activity: &activity,
        projects: &MemoryProjects::default(),
        domains: &MemoryDomains::default(),
        metrics: &MemoryMetrics::default(),
        deployments: &MemoryDeployments::default(),
        bucket: Some(false),
        kept: &InBucket::NoBucket,
        published: false,
        sealer: &world.sealer,
        ids: &ids,
        clock: &world.clock,
        policy: ScalingPolicy::default(),
        plan: Ok(None),
        stranded: &[],
        still_short: &[],
        turns: &crate::autoscale_turns::AnyTime,
    };
    let both = CloudAccounts(vec![&world.cloud, &other]);
    let look = || block_on(autoscaling.tick(|_| Some(&both), &test_release())).unwrap().wrote;
    let refused = look();
    assert!(refused.iter().any(|entry| !entry.done && entry.what.ends_with("try again")), "{refused:?}");
    assert!(world.kept().is_empty());
    world.clock.advance(std::time::Duration::from_secs(600));
    calls_in();
    let added = look();
    assert!(added.iter().any(|entry| entry.done && entry.what.starts_with("added srv_")), "{added:?}");
    assert_eq!((machines(&world.cloud, "provider-token"), machines(&other, "other-token")), (0, 1));
}
