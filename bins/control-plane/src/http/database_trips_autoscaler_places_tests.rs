//! How much of the database a pass of the autoscaler takes (decision 1288): of ten connections the two the loops share,
//! however many teams have a cloud account, and none while a cloud is asked. A team's edge lock is of the locks' own
//! share (decision 0244).

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{FakeBuckets, FakeCloud, ManualClock};
use weft_adapter_postgres::{PgStores, Shares};
use weft_adapter_system::RandomIds;
use weft_application::{LookedAfter, OLD_AFTER};
use weft_domain::{
    AgentReport, CloudAccount, CloudKind, CloudServer, EnvTarget, MachineId, Placement, ProjectId,
    ScalingMode, ServerId, Standing, TeamId, Timestamp,
};
use weft_ports::{CloudStore, ComputeProvider as _, OpenError, Reserved, Sealer, ServerStore as _};
use weft_testkit::time_that_ran::Limit;

use super::relay::{Relay, new_database, run};
use super::sweep_places::stale_uploads;
use super::teams::{plane_of, plane_sharing};
use crate::autoscaler::autoscale_every_team;
use crate::state::{AppState, Postgres};
use crate::upload_sweep::sweep;

/// A few milliseconds: enough for all that may be asked beside something else to be.
const AWAY: Duration = Duration::from_millis(5);

/// As many as a pass looks at side by side.
const TEAMS: usize = 32;

const NOW: u64 = 2 * 60 * 60 * 1_000;
const HETZNER: CloudKind = CloudKind::Hetzner;

fn team(t: usize) -> TeamId {
    TeamId::parse(&format!("team_c{t}")).unwrap()
}

fn server(t: usize) -> ServerId {
    ServerId::parse(&format!("srv_c{t}")).unwrap()
}

/// An account of `team`'s that scales, in which Weft may make `most` servers.
async fn account_of(state: &AppState<Postgres>, team: &TeamId, most: u32) -> CloudAccount {
    let account = CloudAccount {
        team: team.clone(),
        kind: HETZNER,
        region: "fra1".to_owned(),
        max_servers: most,
        scaling: ScalingMode::On,
        sealed_token: state.sealer.seal("provider-token", &format!("cloud-token/{team}/hetzner")),
        created_at: Timestamp::from_millis(1),
        price: None,
        size: None,
    };
    CloudStore::connect(&*state.clouds, account.clone()).await.unwrap();
    account
}

/// For each of `TEAMS` teams an account that scales, and one server in it that called in. Where `made`, it was retired
/// since and its cloud still has it; else its cloud's answer was lost and no list shows it, so each look asks for the
/// list and changes nothing (`kept_unlisted`).
async fn cloud_teams(state: &AppState<Postgres>, made: bool) {
    for t in 0..TEAMS {
        let (team, id) = (team(t), server(t));
        let account = account_of(state, &team, 5).await;
        let server = CloudServer {
            id: id.clone(),
            team: team.clone(),
            kind: HETZNER,
            machine: None,
            region: "fra1".to_owned(),
            created_at: account.created_at,
            size: None,
            price: None,
        };
        assert_eq!(state.clouds.reserve(&account, server.clone(), None).await.unwrap(), Reserved::Kept);
        let report = AgentReport::new("0.1.0", Some(4096));
        assert!(state.servers.seen(&id, &team, &report, Timestamp::from_millis(NOW)).await.unwrap());
        if made {
            let machine = Some(MachineId::parse(&format!("{}", 1_000 + t)).unwrap());
            state.clouds.created(CloudServer { machine, ..server }).await.unwrap();
            assert!(state.servers.stand(&id, Standing::Active, Standing::Draining, false).await.unwrap());
            assert!(state.servers.retire(&id).await.unwrap());
        }
    }
}

struct Far {
    relay: Relay,
    state: AppState<Postgres>,
    cloud: Arc<FakeCloud>,
    clock: Arc<ManualClock>,
}

impl Far {
    /// A control plane that may open ten connections to a database that is `AWAY` and holds what `cloud_teams` made and
    /// `uploads` teams' uploads that are to go. No cloud answers anybody yet.
    async fn of(what: &str, made: bool, uploads: usize) -> Self {
        let url = new_database(&format!("autoscaler_{what}")).await;
        let (before, buckets) = (plane_sharing(&url, Shares::default()).await, Arc::<FakeBuckets>::default());
        cloud_teams(&before, made).await;
        stale_uploads(&before, &buckets, uploads).await;
        let relay = Relay::slow(&url, AWAY).await;
        let cloud = Arc::new(FakeCloud::for_token("provider-token"));
        cloud.answer_nobody();
        let clock = Arc::new(ManualClock::at(NOW));
        let state = plane_sharing(&relay.url, Shares::of(10).unwrap()).await.with_buckets(buckets);
        let mut state = state.with_cloud(HETZNER, Arc::clone(&cloud));
        state.clock = clock.clone();
        Self { relay, state, cloud, clock }
    }

    fn passes(&self) -> tokio::task::JoinHandle<Vec<(TeamId, Result<LookedAfter, String>)>> {
        let state = self.state.clone();
        tokio::spawn(async move { autoscale_every_team(&state).await })
    }

    /// Once so many wait for the cloud.
    async fn waited_on_by(&self, looks: usize) {
        let all = async {
            while self.cloud.held_up() < looks {
                tokio::time::sleep(AWAY).await;
            }
        };
        Limit::of(Duration::from_secs(15))
            .wait_for(all)
            .await
            .expect("a cloud waits for a place, or a place for a cloud");
    }
}

/// Every team was looked at, and there was nothing to do or to say.
fn nothing_done(looks: &[(TeamId, Result<LookedAfter, String>)]) {
    assert_eq!(looks.len(), TEAMS);
    for (team, look) in looks {
        let LookedAfter { wrote, failed, .. } = look.as_ref().unwrap();
        assert!(wrote.is_empty() && failed.is_empty(), "{team}: {look:?}");
    }
}

/// Every cloud answers once the pass's rows are old, so that each look reads its own again. Until 28 December 2026 it had
/// all ten.
#[tokio::test]
async fn a_pass_holds_two_connections_at_most_however_many_teams_read_their_rows_again() {
    let far = Far::of("places", false, 0).await;
    let pass = far.passes();
    far.waited_on_by(TEAMS).await;
    far.clock.advance(OLD_AFTER);
    far.cloud.answer_after_all();
    nothing_done(&pass.await.unwrap());
    assert_eq!(far.relay.most_out(), 2);
}

#[tokio::test]
async fn a_pass_and_the_uploads_sweep_at_once_hold_two_connections_at_most() {
    let far = Far::of("and_sweep", false, TEAMS).await;
    far.cloud.answer_after_all();
    let (looks, swept) = tokio::join!(autoscale_every_team(&far.state), sweep(&far.state));
    nothing_done(&looks);
    assert_eq!((swept, far.relay.most_out()), (2 * TEAMS, 2));
}

#[tokio::test]
async fn no_connection_is_out_while_every_cloud_is_asked_and_none_has_answered() {
    let far = Far::of("silent", false, 0).await;
    let pass = far.passes();
    far.waited_on_by(TEAMS).await;
    Limit::of(Duration::from_secs(15))
        .wait_for(far.relay.all_given_back(0))
        .await
        .expect("a look keeps its connection");
    assert!(!pass.is_finished());
    pass.abort();
}

/// Each look destroys its team's retired server under that team's edge lock, for which it waits in line with the other
/// looks: four are held at once, each on a connection of the locks' share.
#[tokio::test]
async fn a_destroy_that_no_cloud_answers_keeps_its_teams_lock_and_none_of_the_loops_places() {
    let far = Far::of("destroys", true, TEAMS).await;
    let pass = far.passes();
    let locks = usize::try_from(Shares::of(10).unwrap().locks()).unwrap();
    far.waited_on_by(locks).await;
    let swept = Limit::of(Duration::from_secs(15)).wait_for(sweep(&far.state)).await;
    assert_eq!(swept.expect("a look keeps a place"), 2 * TEAMS);
    let places = &far.state.database.loop_places;
    while places.free() < places.most() {
        tokio::time::sleep(AWAY).await;
    }
    assert!(far.cloud.held_up() == locks && !pass.is_finished());
    assert!(far.relay.most_out() <= locks + 2, "{}", far.relay.most_out());
    pass.abort();
}

/// Opens every token but `team_c0`'s, over which it panics: a look opens it with a place in hand.
struct Panics(Arc<dyn Sealer>);

impl Sealer for Panics {
    fn seal(&self, value: &str, context: &str) -> Vec<u8> {
        self.0.seal(value, context)
    }

    fn open(&self, sealed: &[u8], context: &str) -> Result<String, OpenError> {
        assert!(!context.contains("team_c0/"), "made up");
        self.0.open(sealed, context)
    }
}

/// The look at `team_c0` panics, and the one at `team_c1` cannot write what it did.
#[tokio::test]
async fn a_look_that_fails_or_panics_gives_its_place_back_and_the_others_go_on() {
    let mut far = Far::of("fails", true, 0).await;
    far.state.sealer = Arc::new(Panics(Arc::clone(&far.state.sealer)));
    far.cloud.answer_after_all();
    for statement in [
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''made up''; END'",
        "CREATE TRIGGER refuses BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.team = 'team_c1') \
         EXECUTE FUNCTION refuse()",
    ] {
        run(&far.relay.url, statement).await;
    }
    let looks = autoscale_every_team(&far.state).await;
    assert_eq!(looks.len(), TEAMS);
    for (looked_at, look) in looks {
        match looked_at.as_str() {
            "team_c0" => assert_eq!(look.unwrap_err(), "its look panicked"),
            "team_c1" => assert!(look.unwrap_err().contains("made up")),
            _ => assert!(look.unwrap().wrote[0].what.starts_with("destroyed srv_c")),
        }
    }
    let places = &far.state.database.loop_places;
    let all_back = async {
        far.relay.all_given_back(0).await;
        while places.free() < places.most() {
            tokio::time::sleep(AWAY).await;
        }
    };
    Limit::of(Duration::from_secs(15)).wait_for(all_back).await.expect("a place is not given back");
}

/// `specs/tla/Autoscaler.tla`: a server is made only after a reservation under its account's limit, a compare-and-set in
/// the store, whenever a pass's one place lets it come to that. Each team's own server is full, and each account may hold
/// one more.
#[tokio::test]
async fn two_control_planes_with_one_place_each_pass_no_accounts_limit() {
    let url = new_database("autoscaler_two_planes").await;
    let before = plane_sharing(&url, Shares::default()).await;
    let now = Timestamp::from_millis(NOW);
    for t in 0..TEAMS {
        let (team, own) = (team(t), server(t));
        account_of(&before, &team, 1).await;
        let report = AgentReport::new("0.1.0", Some(1024));
        assert!(before.servers.seen(&own, &team, &report, now).await.unwrap());
        let full = Placement {
            project: ProjectId::parse(&format!("prj_c{t}")).unwrap(),
            environment: EnvTarget::Production,
            server: own,
            memory_mb: 1000,
            placed_at: now,
        };
        before.servers.place_regardless(full).await.unwrap();
    }
    let relay = Relay::slow(&url, AWAY).await;
    let cloud = Arc::new(FakeCloud::for_token("provider-token"));
    let plane = async || {
        let stores = PgStores::connect_sharing(&relay.url, Shares::of(5).unwrap()).await.unwrap();
        let mut state = plane_of(&stores, RandomIds).with_cloud(HETZNER, Arc::clone(&cloud));
        state.clock = Arc::new(ManualClock::at(NOW));
        assert_eq!(state.database.loop_places.most(), 1);
        state
    };
    let (one, other) = (plane().await, plane().await);
    let (mine, theirs) = tokio::join!(autoscale_every_team(&one), autoscale_every_team(&other));
    let added = |looks: Vec<(TeamId, Result<LookedAfter, String>)>| {
        let wrote = looks.into_iter().flat_map(|(_, look)| look.unwrap().wrote);
        wrote.filter(|entry| entry.what.starts_with("added srv_")).count()
    };
    let (mine, theirs) = (added(mine), added(theirs));
    assert_eq!(mine + theirs, TEAMS);
    assert!(mine > 0 && theirs > 0, "{mine} and {theirs}: never both at work, so this showed nothing");
    assert_eq!(cloud.list("provider-token", "weft").await.unwrap().len(), TEAMS);
    for t in 0..TEAMS {
        assert_eq!(one.clouds.servers(&team(t)).await.unwrap().len(), 1);
    }
}
