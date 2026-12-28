//! A pass of the autoscaler over two teams with a cloud account each, whose servers it reads once for both (decision
//! 1240): each look goes by its own team's, and what cannot be read costs whom it must and nobody else.

use weft_adapter_fakes::{CloudAccounts, FakeBuckets, FakeCloud, ManualClock, MemoryServers};
use weft_domain::{
    AgentReport, BOOT_DEADLINE, CloudAccount, CloudKind, CloudServer, EnvTarget, MinuteTotals, Placement,
    ProjectId, RESERVATION_SETTLES, Revision, RevisionStatus, ScalingMode, ServerId, ServerPhase,
    machine_name, phase_of,
};
use weft_ports::{
    ActivityStore, Clock as _, ComputeProvider, DeploymentStore, MINUTE_MS, MetricRow, MetricStore,
    MoveStore, ProjectStore, ProviderError,
};
use weft_testkit::deployment_store::revision;
use weft_testkit::project_store::project;
use weft_testkit::{TracedEvent, block_on, heard_on_every_thread, traced_through};

use super::*;
use crate::fixtures::{bucket_of, keeps};
use crate::state::InMemory;

#[path = "autoscaler_apps_tests.rs"]
mod apps;
#[path = "autoscaler_places_tests.rs"]
mod places;
#[path = "autoscaler_plans_tests.rs"]
mod plans;

const HETZNER: CloudKind = CloudKind::Hetzner;

/// Two teams, `team_a` and `team_b`, each with a server of its own and an account of its own at one provider.
struct World {
    state: AppState<InMemory>,
    clock: Arc<ManualClock>,
    buckets: Arc<FakeBuckets>,
    teams: [TeamId; 2],
    accounts: [&'static FakeCloud; 2],
}

impl World {
    async fn new() -> Self {
        let accounts = [("token-a", 0), ("token-b", 100)]
            .map(|(token, made)| &*Box::leak(Box::new(FakeCloud::for_token(token).numbered_after(made))));
        let clock = Arc::new(ManualClock::at(1_000_000));
        let buckets = Arc::new(FakeBuckets::default());
        let state = crate::http::tests::state().with_buckets(Arc::clone(&buckets));
        let mut state = state.with_cloud(HETZNER, CloudAccounts(accounts.to_vec()));
        state.clock = clock.clone();
        let teams = ["team_a", "team_b"].map(|id| TeamId::parse(id).unwrap());
        for (team, token) in teams.iter().zip(["token-a", "token-b"]) {
            let account = CloudAccount {
                team: team.clone(),
                kind: HETZNER,
                region: "fra1".to_owned(),
                max_servers: 5,
                scaling: ScalingMode::On,
                sealed_token: state.sealer.seal(token, &format!("cloud-token/{team}/hetzner")),
                created_at: clock.now(),
                price: None,
                size: None,
            };
            state.clouds.connect(account).await.unwrap();
        }
        let world = Self { state, clock, buckets, teams, accounts };
        world.own_servers_call_in().await;
        world
    }

    async fn calls_in(&self, team: &TeamId, server: &ServerId) {
        let report = AgentReport::new("0.1.0", Some(4096));
        assert!(self.state.servers.seen(server, team, &report, self.clock.now()).await.unwrap());
    }

    async fn own_servers_call_in(&self) {
        for team in &self.teams {
            self.calls_in(team, &ServerId::parse(&format!("srv_own_{team}")).unwrap()).await;
        }
    }

    /// A server Weft made for `team`, which called in and runs nothing.
    async fn made(&self, team: &TeamId) -> ServerId {
        let (cloud, release) = (self.state.provider(HETZNER).unwrap(), release(&self.state, team));
        let (made, _) = self.state.clouds(team).create_server(cloud, HETZNER, &release, None).await.unwrap();
        self.calls_in(team, &made.id).await;
        made.id
    }

    /// One that was retired, and that its cloud still has.
    async fn retired(&self, team: &TeamId) -> ServerId {
        let server = self.made(team).await;
        let (active, draining) = (Standing::Active, Standing::Draining);
        assert!(self.state.servers.stand(&server, active, draining, false).await.unwrap());
        assert!(self.state.servers.retire(&server).await.unwrap());
        server
    }

    /// One that `team`'s cloud made, with its answer lost.
    async fn unanswered(&self, team: &TeamId, account: &FakeCloud) -> ServerId {
        account.lose_next_answer();
        let (cloud, release) = (self.state.provider(HETZNER).unwrap(), release(&self.state, team));
        self.state.clouds(team).create_server(cloud, HETZNER, &release, None).await.unwrap_err();
        let made = self.state.clouds.servers(team).await.unwrap();
        made.into_iter().find(|server| server.machine.is_none()).unwrap().id
    }

    /// `team`'s own server runs `memory_mb` of an app, whose id this is.
    async fn runs(&self, team: &TeamId, name: &str, memory_mb: u64) -> ProjectId {
        let project = project(&format!("prj_{name}_{team}"), team.as_str(), name);
        let placement = Placement {
            project: project.id.clone(),
            environment: EnvTarget::Production,
            server: ServerId::parse(&format!("srv_own_{team}")).unwrap(),
            memory_mb,
            placed_at: self.clock.now(),
        };
        let id = project.id.clone();
        self.state.projects.create(project).await.unwrap();
        self.state.servers.place_regardless(placement).await.unwrap();
        id
    }

    /// `team` has a bucket and two servers of its own, one of them kept busy by two apps deployed from a folder, whose
    /// builds the bucket holds.
    async fn busy(&self, team: &TeamId) {
        let now = self.clock.now();
        let own = format!("srv_own_{team}");
        for server in [&own, &format!("srv_quiet_{team}")] {
            let report = AgentReport { cpus: Some(2), ..AgentReport::new("0.1.0", Some(4096)) };
            let server = ServerId::parse(server).unwrap();
            assert!(self.state.servers.seen(&server, team, &report, now).await.unwrap());
        }
        let bucket = bucket_of(&self.state, &self.buckets, team).await;
        let last = now.as_millis() - now.as_millis() % MINUTE_MS - MINUTE_MS;
        for (name, percent) in [("shop", 60), ("blog", 30)] {
            let id = self.runs(team, name, 512).await;
            let ready = revision(&format!("rev_{id}"), id.as_str(), RevisionStatus::Ready, 1);
            self.state.deployments.add_revision(Revision { commit: None, ..ready.clone() }).await.unwrap();
            keeps(&bucket, &id, ready.id.as_str()).await;
            let cpu_ms = Some(percent * 2 * MINUTE_MS / 100);
            let totals = MinuteTotals { requests: 600, p95_us: 20_000, cpu_ms, ..MinuteTotals::default() };
            let minute = |back| MetricRow {
                revision: ready.id.to_string(),
                server: own.clone(),
                minute: last - back * MINUTE_MS,
                totals,
            };
            self.state.metrics.record(&id, (0..15).map(minute).collect(), now).await.unwrap();
        }
    }

    /// What `team`'s log says, oldest first.
    async fn log(&self, team: &TeamId) -> Vec<String> {
        let entries = self.state.activity.recent(team, 50).await.unwrap();
        entries.into_iter().rev().map(|entry| entry.what).collect()
    }

    /// The names of the machines in the account `token` opens.
    async fn machines(&self, account: usize) -> Vec<String> {
        let token = ["token-a", "token-b"][account];
        let machines = self.accounts[account].list(token, "weft").await.unwrap();
        machines.into_iter().map(|machine| machine.name).collect()
    }

    /// What a pass says it could not do, in the process's log: whose, and why.
    async fn errors_of_a_pass(&self) -> Vec<(String, String)> {
        heard_on_every_thread();
        let ((), said) = traced_through(pass(&self.state)).await;
        let field = |line: &TracedEvent, name: &str| line.fields[name].clone();
        said.iter()
            .filter(|line| line.level == "ERROR")
            .map(|line| (field(line, "team"), field(line, "error")))
            .collect()
    }
}

/// `specs/tla/ServerLifecycle.tla`, `must-fail-crossteam`: settled or destroyed against the other's account, a server is
/// "not found" there, and forgotten while its machine runs on and is billed.
#[tokio::test]
async fn each_teams_servers_are_settled_and_destroyed_in_its_own_account_and_log() {
    let world = World::new().await;
    let mut expected = Vec::new();
    for (team, account) in world.teams.iter().zip(world.accounts) {
        let (retired, lost) = (world.retired(team).await, world.unanswered(team, account).await);
        let found = format!("found {lost}: hetzner made it, though its answer was lost");
        expected.push((lost, vec![found, format!("destroyed {retired} in hetzner")]));
    }
    world.clock.advance(RESERVATION_SETTLES);
    let reads = world.state.clouds.looks();
    let looks = autoscale_every_team(&world.state).await;
    // The fakes read for a list of teams by reading for each: nothing was read again.
    assert_eq!(world.state.clouds.looks() - reads, 2);
    assert_eq!(looks.len(), 2);
    for (i, ((team, look), (lost, entries))) in looks.into_iter().zip(expected).enumerate() {
        let look = look.unwrap();
        assert_eq!((&team, look.failed.len()), (&world.teams[i], 0), "{look:?}");
        assert_eq!(world.log(&team).await, entries, "{team}");
        assert_eq!(world.machines(i).await, [machine_name(&lost)], "{team}");
        let left: Vec<CloudServer> = world.state.clouds.servers(&team).await.unwrap();
        let phases: Vec<_> = left.iter().map(|server| (&server.id, phase_of(server, None))).collect();
        assert_eq!(phases, [(&lost, ServerPhase::Booting)], "{team}");
    }
}

/// `NoneForgottenInUse` in the same model rests on the record of a retired server: without it, one that is past its boot
/// deadline reads as one that never called in.
#[tokio::test]
async fn a_retired_server_its_cloud_has_not_destroyed_is_asked_for_again_and_not_given_up_on() {
    let world = World::new().await;
    let [team, _] = &world.teams;
    let retired = world.retired(team).await;
    let name = machine_name(&retired);
    world.accounts[0].refuse_to_destroy(&name, ProviderError::Unavailable("timed out".to_owned()));
    world.clock.advance(BOOT_DEADLINE);
    world.own_servers_call_in().await;
    assert_eq!(world.errors_of_a_pass().await, []);
    let said = world.log(team).await;
    let not_yet = format!("retired {retired}, which hetzner has not destroyed yet: ");
    assert!(said.len() == 1 && said[0].starts_with(&not_yet), "{said:?}");
    world.accounts[0].destroys_again(&name);
    assert_eq!(world.errors_of_a_pass().await, []);
    assert_eq!(world.log(team).await[1..], [format!("destroyed {retired} in hetzner")]);
    assert_eq!(world.machines(0).await, [""; 0]);
}

const UNREAD: &str = "the server registry is unavailable: the fake servers were told to fail";

#[tokio::test]
async fn a_read_for_all_teams_that_fails_skips_the_pass_and_says_so_once() {
    let world = World::new().await;
    let [a, b] = &world.teams;
    let retired = [world.retired(a).await, world.retired(b).await];
    world.state.servers.fail_list(b, true);
    let said = world.errors_of_a_pass().await;
    assert!(said.len() == 1 && said[0].1 == UNREAD, "{said:?}");
    assert_eq!((world.log(a).await, world.log(b).await), (vec![], vec![]), "no team was looked at");
    world.state.servers.fail_list(b, false);
    assert_eq!(world.errors_of_a_pass().await, []);
    for (team, server) in world.teams.iter().zip(retired) {
        assert_eq!(world.log(team).await, [format!("destroyed {server} in hetzner")]);
    }
}

/// Has `change` happen after the next read of a team's servers or its edge, once `before` more of them were made.
fn after_looks(servers: &MemoryServers, before: u32, change: Box<dyn FnOnce(&MemoryServers) + Send>) {
    servers.after_the_next_look(move |servers| match before {
        0 => change(servers),
        more => after_looks(servers, more - 1, change),
    });
}

/// By the time `team_a`'s look begins the rows are old, and its servers cannot be read.
#[tokio::test]
async fn a_team_whose_old_rows_cannot_be_read_again_has_no_look_and_the_others_have_theirs() {
    let world = World::new().await;
    let [a, b] = &world.teams;
    let (_, theirs) = (world.retired(a).await, world.retired(b).await);
    let (clock, team) = (Arc::clone(&world.clock), a.clone());
    let goes = move |servers: &MemoryServers| {
        clock.advance(weft_application::OLD_AFTER);
        servers.fail_list(&team, true);
    };
    // The pass reads the servers of both.
    after_looks(&world.state.servers, 1, Box::new(goes));
    assert_eq!(world.errors_of_a_pass().await, [(a.to_string(), UNREAD.to_owned())]);
    assert_eq!((world.log(a).await, world.machines(0).await.len()), (vec![], 1), "nothing was done for it");
    assert_eq!(world.log(b).await, [format!("destroyed {theirs} in hetzner")]);
}

/// `team_a`'s cloud takes five seconds to refuse, and then its servers cannot be read: what the upkeep wrote stays, and
/// the server that runs nothing is not drained.
#[tokio::test]
async fn a_pool_whose_old_rows_cannot_be_read_again_is_not_weighed_and_the_other_looks_go_on() {
    let world = World::new().await;
    let [a, b] = &world.teams;
    let (kept, idle, theirs) = (world.retired(a).await, world.made(a).await, world.retired(b).await);
    let busy = ProviderError::Unavailable("timed out".to_owned());
    world.accounts[0].refuse_to_destroy(&machine_name(&kept), busy);
    let (clock, team) = (Arc::clone(&world.clock), a.clone());
    let goes = move |servers: &MemoryServers| {
        clock.advance(weft_application::OLD_AFTER);
        servers.fail_list(&team, true);
    };
    // After the servers of both teams, the read of `team_a`'s edge, just before its cloud is asked.
    after_looks(&world.state.servers, 2, Box::new(goes));
    assert_eq!(world.errors_of_a_pass().await, [(a.to_string(), UNREAD.to_owned())]);
    let said = world.log(a).await;
    let not_yet = format!("retired {kept}, which hetzner has not destroyed yet: ");
    assert!(said.len() == 1 && said[0].starts_with(&not_yet), "{said:?}");
    assert_eq!(world.log(b).await, [format!("destroyed {theirs} in hetzner")]);

    // Read again, the pool is weighed.
    world.state.servers.fail_list(a, false);
    assert_eq!(world.errors_of_a_pass().await, []);
    assert_eq!(world.log(a).await[1..], [format!("draining {idle}, which runs no apps, to remove it")]);
}

/// `specs/tla/ServerLifecycle.tla`, `must-fail-anymode`: what a look does, it does as its own team's account allows.
#[tokio::test]
async fn of_two_teams_only_the_one_whose_account_is_on_and_not_in_a_dry_run_has_servers_changed() {
    let world = World::new().await;
    let [on, dry] = &world.teams;
    assert!(world.state.clouds.set_scaling(dry, HETZNER, ScalingMode::DryRun).await.unwrap());
    for team in &world.teams {
        world.runs(team, "shop", 4_000).await;
    }
    assert_eq!(world.errors_of_a_pass().await, []);
    let added = world.log(on).await;
    assert!(added.len() == 1 && added[0].starts_with("added srv_"), "{added:?}");
    assert_eq!(world.log(dry).await, ["would add a server in hetzner"]);
    assert_eq!((world.machines(0).await.len(), world.machines(1).await.len()), (1, 0));
}

/// The pass read an account that was on. It is switched, and six seconds go by, before the look at it begins, and in the
/// other case while the upkeep asks its cloud.
#[tokio::test]
async fn an_account_switched_to_a_dry_run_after_the_pass_read_gets_no_server() {
    for looks_before in [1, 2] {
        let world = World::new().await;
        let [team, _] = &world.teams;
        let retired = world.retired(team).await;
        let busy = ProviderError::Unavailable("timed out".to_owned());
        world.accounts[0].refuse_to_destroy(&machine_name(&retired), busy);
        world.runs(team, "shop", 4_000).await;
        let (clock, clouds, switched) =
            (Arc::clone(&world.clock), Arc::clone(&world.state.clouds), team.clone());
        let goes = move |_: &MemoryServers| {
            clock.advance(Duration::from_secs(6));
            assert!(block_on(clouds.set_scaling(&switched, HETZNER, ScalingMode::DryRun)).unwrap());
        };
        after_looks(&world.state.servers, looks_before, Box::new(goes));
        assert_eq!(world.errors_of_a_pass().await, []);
        let said = world.log(team).await;
        assert_eq!(said[1..], ["would add a server in hetzner"], "{looks_before}: {said:?}");
        assert_eq!(world.machines(0).await, [machine_name(&retired)], "{looks_before}");
    }
}

/// `specs/tla/Autoscaler.tla`, `must-fail-only`: with a bucket nobody could read, the only build of an app may be on its
/// server.
#[tokio::test]
async fn a_bucket_that_does_not_read_back_keeps_its_own_teams_apps_where_they_are_and_no_others() {
    let world = World::new().await;
    let [a, b] = &world.teams;
    world.busy(a).await;
    world.busy(b).await;
    world.state.storage.fail_for(a);
    let unread = "storage connections are unavailable: the row does not read back";
    assert_eq!(world.errors_of_a_pass().await, [(a.to_string(), unread.to_owned())]);
    let moving = world.state.servers.moving().await.unwrap();
    let from: Vec<_> = moving.iter().map(|one| one.from.to_string()).collect();
    assert_eq!(from, [format!("srv_own_{b}")]);
}

#[tokio::test]
async fn a_read_of_every_bucket_that_fails_stops_no_look_moves_no_app_and_is_said_once() {
    let world = World::new().await;
    let [a, b] = &world.teams;
    world.busy(a).await;
    let theirs = world.retired(b).await;
    world.state.storage.fail(true);
    let unread = "storage connections are unavailable: the connection was lost";
    assert_eq!(world.errors_of_a_pass().await, [(TeamId::first().to_string(), unread.to_owned())]);
    assert_eq!(world.state.servers.moving().await.unwrap(), []);
    assert_eq!(world.log(b).await, [format!("destroyed {theirs} in hetzner")]);
    world.state.storage.fail(false);
    assert_eq!(world.errors_of_a_pass().await, []);
    assert_eq!(world.state.servers.moving().await.unwrap().len(), 1, "once it is read again");
}

#[tokio::test]
async fn a_read_of_the_accounts_or_the_last_entries_that_fails_skips_the_pass() {
    let world = World::new().await;
    let [a, b] = &world.teams;
    let retired = [world.retired(a).await, world.retired(b).await];
    for (accounts, unread) in [(true, "the fake clouds were told to fail"), (false, "told to refuse them")] {
        let fails = |failing| match accounts {
            true => world.state.clouds.fail_accounts(failing),
            false => world.state.activity.fail_recent_by(failing),
        };
        fails(true);
        let said = world.errors_of_a_pass().await;
        assert!(said.len() == 1 && said[0].1.ends_with(unread), "{said:?}");
        assert_eq!((world.log(a).await, world.log(b).await), (vec![], vec![]), "no team was looked at");
        fails(false);
    }
    assert_eq!(world.errors_of_a_pass().await, []);
    for (team, server) in world.teams.iter().zip(retired) {
        assert_eq!(world.log(team).await, [format!("destroyed {server} in hetzner")]);
    }
}
