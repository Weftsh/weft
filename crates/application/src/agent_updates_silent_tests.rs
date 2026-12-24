//! A server that says a release broke its apps, as the control plane hears it.

use super::*;

impl World {
    /// `server`, on `runs`, claims saying that release 1.4.0 broke `apps` of its apps.
    fn says_silent(&self, server: &ServerId, runs: &str, apps: usize) -> Option<Instruction> {
        let apps: Vec<String> = (0..apps).map(|n| format!("prj_{n}")).collect();
        let apps: Vec<&str> = apps.iter().map(String::as_str).collect();
        self.called_in(std::slice::from_ref(server), runs);
        let calling = Calling {
            server,
            team: &TeamId::first(),
            runs,
            updates_itself: true,
            went_back: None,
            unanswered: false,
            apps_silent: Some(("1.4.0", &apps)),
        };
        block_on(self.updates().heard(calling)).unwrap().map(|told| told.instruction)
    }
}

/// Its first call on the release is heard first, and what it says of its apps after that: both may be one claim.
#[test]
fn is_told_to_go_back_in_the_answer_to_the_claim_that_says_so_and_until_it_has() {
    let world = world();
    let servers = fleet(4);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0").remove(0);
    assert_eq!(world.says_silent(&canary, "1.4.0", 2), Some(Instruction::GoBack));
    assert_eq!(world.claim(&canary, "1.4.0", None), Some(Instruction::GoBack), "the answer was lost");
    assert_eq!(world.every_claim(&servers, "1.3.0"), [], "back, and offered to nobody of the team again");
    let why = format!("{canary} runs 1.4.0, but 2 app(s) that answered before it no longer do");
    assert_eq!(world.stopped(), Some(why));
}

#[test]
fn says_nothing_of_the_release_once_its_hour_is_over() {
    let world = world();
    let servers = fleet(4);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0").remove(0);
    world.claim(&canary, "1.4.0", None);
    world.passes(weft_domain::SOAK_SECONDS, &canary, "1.4.0");
    let before = world.rollout();
    assert_eq!(world.says_silent(&canary, "1.4.0", 1), None);
    assert_eq!(world.rollout(), before);
}

#[test]
fn in_a_finished_rollout_goes_back_alone() {
    let world = world();
    let servers = fleet(2);
    world.called_in(&servers, "1.3.0");
    let canary = world.every_claim(&servers, "1.3.0").remove(0);
    world.claim(&canary, "1.4.0", None);
    world.an_hour_passes(std::slice::from_ref(&canary), &servers);
    let other = world.every_claim(&servers, "1.3.0").remove(0);
    world.claim(&other, "1.4.0", None);
    world.passes(weft_domain::SOAK_SECONDS + weft_domain::QUIET_SECONDS, &canary, "1.4.0");
    let late = server(900);
    assert_eq!(world.claim(&late, "1.2.0", None), Some(Instruction::Take));
    assert_eq!(world.says_silent(&late, "1.4.0", 1), Some(Instruction::GoBack));
    for others in [&canary, &other] {
        assert_eq!(world.claim(others, "1.4.0", None), None, "{others}");
    }
    assert_eq!(world.claim(&late, "1.2.0", None), None, "back, and not offered it again");
    assert_eq!(world.stopped(), None);
}
