//! What a team is told of a server that a release broke the apps of (`specs/tla/RolloutTold.tla`): once, with the names
//! of its own projects and nobody else's.

use weft_domain::{Activity, EmailAddress};
use weft_ports::{ActivityStore, AlertStore, ProjectStore};
use weft_testkit::project_store::project;
use weft_testkit::tells_of_servers::mailed_by;
use weft_testkit::traced::traced;

use super::*;

const COULD_NOT_READ: &str = "its team is told how many apps a release broke, and not which";

fn operators() -> TeamId {
    TeamId::first()
}

impl<R: TellsOfRollout<MemoryActivity>> World<R> {
    /// `server`, on 1.4.0, claims saying that it broke the apps of `projects`.
    pub(super) fn says_broke(
        &self,
        server: &ServerId,
        projects: &[&str],
    ) -> Result<Option<Instruction>, AgentUpdateError> {
        let calling = Calling {
            server,
            team: &operators(),
            runs: "1.4.0",
            updates_itself: true,
            went_back: None,
            unanswered: false,
            apps_silent: Some(("1.4.0", projects)),
        };
        Ok(block_on(self.updates().heard(calling))?.map(|told| told.instruction))
    }

    fn has_project(&self, id: &str, team: &TeamId, name: &str) {
        block_on(self.projects.create(project(id, team.as_str(), name))).unwrap();
    }

    fn log_of(&self, team: &TeamId) -> Vec<Activity> {
        block_on(self.activity.recent(team, 100)).unwrap()
    }

    /// Why, in each entry of the operator's team's log.
    pub(super) fn whys(&self) -> Vec<String> {
        self.log_of(&operators()).into_iter().map(|entry| entry.why).collect()
    }
}

/// A server that took 1.4.0 and called in on it, in a team that has the project `shop`.
pub(super) fn runs_it<R: TellsOfRollout<MemoryActivity>>(world: World<R>) -> (World<R>, ServerId) {
    world.has_project("prj_shop", &operators(), "shop");
    let canary = server(1);
    assert_eq!(world.claim(&canary, "1.3.0", None), Some(Instruction::Take));
    assert_eq!(world.claim(&canary, "1.4.0", None), None);
    (world, canary)
}

#[test]
fn its_team_reads_once_which_apps_in_its_log_and_by_mail() {
    let (world, canary) = runs_it(world());
    world.has_project("prj_api", &operators(), "api");
    let ops = EmailAddress::parse("ops@example.com").unwrap();
    let hour = world.clock.now().plus(Duration::from_secs(3600));
    block_on(world.activity.add_address(&operators(), &ops, "digest", world.clock.now(), hour)).unwrap();
    block_on(world.activity.confirm("digest", world.clock.now())).unwrap().unwrap();
    for _ in 0..3 {
        assert_eq!(world.says_broke(&canary, &["prj_shop", "prj_api"]).unwrap(), Some(Instruction::GoBack));
    }
    let what = "srv_1 goes back to the Weft release it ran before 1.4.0";
    let entry = Activity {
        team: operators(),
        at: world.clock.now(),
        by: WATCHER.to_owned(),
        what: what.to_owned(),
        why: "shop and api answered before it took 1.4.0, and have not for ten minutes since".to_owned(),
        done: true,
    };
    assert_eq!(world.log_of(&operators()), [entry]);
    let now = world.clock.now().as_millis();
    assert_eq!(block_on(mailed_by(&world.activity, now)), [what], "mailed at once, and once");
}

/// A server names what it likes: another team's project, or one nobody has, is a number to its team and to the log.
#[test]
fn another_teams_project_is_counted_and_named_to_nobody() {
    let other = TeamId::parse("team_other").unwrap();
    for (says, why) in [
        (&["prj_theirs", "prj_shop", "prj_none"][..], "shop and 2 more answered"),
        (&["prj_theirs"][..], "1 app answered"),
    ] {
        let (world, canary) = runs_it(world());
        world.has_project("prj_theirs", &other, "zebrafinch");
        let (told, lines) = traced(|| world.says_broke(&canary, says).unwrap());
        assert_eq!(told, Some(Instruction::GoBack));
        assert!(world.whys()[0].starts_with(why), "{:?}", world.whys());
        assert!(world.log_of(&other).is_empty());
        let seen = format!("{:?}{lines:?}{:?}", world.log_of(&operators()), world.rollout());
        assert!(!seen.contains("zebrafinch") && !seen.contains("prj_"), "{seen}");
    }
}

/// Each time the names are looked for says so here, as the store of the projects does not answer.
#[test]
fn goes_back_though_the_names_cannot_be_read_which_are_looked_for_as_it_turns_unhealthy_alone() {
    let (world, canary) = runs_it(world());
    world.projects.fail(true);
    let looked = |code: &dyn Fn() -> Option<Instruction>| {
        let (told, lines) = traced(code);
        (told, lines.iter().filter(|line| line.message() == COULD_NOT_READ).count())
    };
    assert_eq!(looked(&|| world.claim(&canary, "1.4.0", None)), (None, 0));
    let says = || world.says_broke(&canary, &["prj_shop", "prj_api"]).unwrap();
    assert_eq!(looked(&says), (Some(Instruction::GoBack), 1));
    assert_eq!(looked(&says), (Some(Instruction::GoBack), 0), "said again");
    assert_eq!(world.whys(), ["2 apps answered before it took 1.4.0, and have not for ten minutes since"]);
}

#[test]
fn a_word_that_cannot_be_written_leaves_the_server_to_say_so_again() {
    let (world, canary) = runs_it(world());
    let before = world.rollout();
    world.activity.fail_next_word();
    world.says_broke(&canary, &["prj_shop"]).unwrap_err();
    assert_eq!((world.rollout(), world.whys().len()), (before, 0));
    assert_eq!(world.says_broke(&canary, &["prj_shop"]).unwrap(), Some(Instruction::GoBack));
    assert_eq!(world.whys().len(), 1);
}
