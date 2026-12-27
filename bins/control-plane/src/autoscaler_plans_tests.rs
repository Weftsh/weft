//! Which teams' plans let them add a server, as a pass over two teams reads it once for both (decision 1240).

use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_domain::{PlanStanding, TeamBilling};
use weft_testkit::billing_store::save;

use super::*;

const UNREAD: &str =
    "billing cannot be read right now: billing is unavailable: the fake billing was told to fail";
const HELD_BACK: &str = "held back from adding a server in hetzner: ";

impl World {
    /// The same, on a control plane that bills.
    async fn billed() -> Self {
        let mut world = Self::new().await;
        let stripe = Arc::new(FakeStripe::default());
        world.state = world.state.with_stripe(stripe, "whsec_a_made_up_secret_for_tests_0", PLAN_PRICE);
        world
    }

    async fn stands(&self, team: &TeamId, standing: PlanStanding) {
        save(&*self.state.billing, &TeamBilling { standing, ..TeamBilling::new(team.clone()) }).await;
    }

    /// What a pass reads of both teams.
    async fn rows(&self) -> PoolRows {
        let spreads = spreads(&self.state).await.unwrap();
        pool_rows(&self.state, &self.teams, &self.teams, spreads).await.unwrap()
    }

    /// What the look at `team` by `rows` wrote.
    async fn looks(&self, team: &TeamId, rows: &PoolRows) -> Vec<String> {
        let looked = look(&self.state, team, true, rows).await.unwrap();
        assert_eq!(looked.failed, [""; 0]);
        looked.wrote.into_iter().map(|entry| entry.what).collect()
    }
}

/// `specs/tla/Autoscaler.tla`, `must-fail`: a server is made only by a reservation that is judged as it is kept. The
/// team's one server is full as the pass reads it, and a person adds the second before the look.
#[tokio::test]
async fn a_team_without_a_plan_that_got_its_second_server_after_the_pass_read_gets_no_third() {
    for (gets_a_second, machines) in [(false, 2), (true, 2)] {
        let world = World::billed().await;
        let [team, _] = &world.teams;
        let own = ServerId::parse(&format!("srv_own_{team}")).unwrap();
        assert!(world.state.servers.stand(&own, Standing::Active, Standing::Draining, false).await.unwrap());
        assert!(world.state.servers.retire(&own).await.unwrap());
        let placement = Placement {
            project: ProjectId::parse("prj_shop").unwrap(),
            environment: EnvTarget::Production,
            server: world.made(team).await,
            memory_mb: 4_000,
            placed_at: world.clock.now(),
        };
        world.state.servers.place_regardless(placement).await.unwrap();
        let rows = world.rows().await;
        if gets_a_second {
            world.made(team).await;
        }
        let said = world.looks(team, &rows).await;
        let expected = if gets_a_second { HELD_BACK } else { "added srv_" };
        assert!(said.len() == 1 && said[0].starts_with(expected), "{gets_a_second}: {said:?}");
        assert_eq!(world.machines(0).await.len(), machines, "{gets_a_second}");
    }
}

#[tokio::test]
async fn a_plan_that_does_not_read_back_costs_its_own_team_its_look_and_no_other() {
    let world = World::billed().await;
    let [a, b] = &world.teams;
    let (_, theirs) = (world.retired(a).await, world.retired(b).await);
    world.state.billing.fail(a, true);
    assert_eq!(world.errors_of_a_pass().await, [(a.to_string(), UNREAD.to_owned())]);
    assert_eq!((world.log(a).await, world.machines(0).await.len()), (vec![], 1), "nothing was done for it");
    assert_eq!(world.log(b).await, [format!("destroyed {theirs} in hetzner")]);
}

#[tokio::test]
async fn a_control_plane_that_does_not_bill_reads_no_plan() {
    let world = World::new().await;
    for team in &world.teams {
        world.state.billing.fail(team, true);
        world.runs(team, "shop", 4_000).await;
    }
    assert_eq!(world.errors_of_a_pass().await, []);
    assert_eq!((world.machines(0).await.len(), world.machines(1).await.len()), (1, 1));
}

/// The plan was on as the pass read it, and lapses before the look, or cannot be read again by then.
#[tokio::test]
async fn a_look_goes_by_the_plan_as_it_was_read_until_that_is_five_seconds_old() {
    let old = weft_application::OLD_AFTER;
    for (passed, expected) in [(old.saturating_sub(Duration::from_millis(1)), "added srv_"), (old, HELD_BACK)]
    {
        let world = World::billed().await;
        let [team, _] = &world.teams;
        world.stands(team, PlanStanding::Active).await;
        world.runs(team, "shop", 4_000).await;
        let rows = world.rows().await;
        world.stands(team, PlanStanding::Lapsed).await;
        world.clock.advance(passed);
        let said = world.looks(team, &rows).await;
        assert!(said.len() == 1 && said[0].starts_with(expected), "after {passed:?}: {said:?}");
        world.clock.advance(old);
        world.state.billing.fail(team, true);
        assert_eq!(look(&world.state, team, true, &rows).await.unwrap_err(), UNREAD, "after {passed:?}");
    }
}

/// Its cloud account came after the pass had read which teams have one, so its plan was not asked for.
#[tokio::test]
async fn a_team_whose_plan_nobody_asked_for_gets_no_server() {
    let world = World::billed().await;
    let [team, _] = &world.teams;
    world.runs(team, "shop", 4_000).await;
    let looked = autoscale_once(&world.state, team, false).await;
    let why = "billing cannot be read right now: the team had no cloud account yet";
    assert_eq!(looked.unwrap_err(), why);
    assert_eq!(world.machines(0).await, [""; 0]);
}
