//! `crate::moves_led` held to `specs/tla/MovedCertificates.tla`, over any order of the two servers' words, their silence
//! and the time; and a lead that the activity log tells of, held to `specs/tla/StepTold.tla`.

use proptest::prelude::*;
use weft_domain::moves::LEAD_DEADLINE;
use weft_domain::{TeamId, failover};

use super::led::{active, switched};
use super::*;

const NAMES: [&str; 2] = ["docs.example.com", "www.example.com"];

#[derive(Debug, Clone)]
enum Step {
    /// srv_1's agent says that it has a certificate for each name.
    OldSays,
    /// srv_1's agent says nothing of the app, as while it hands it over.
    OldNamesNone,
    /// srv_1's agent calls, and says nothing more of its certificates.
    OldCalls,
    /// The authority gives srv_2 a certificate for one of the names.
    Issued(usize),
    /// srv_2's agent says which it has.
    NewSays,
    Passes(u64),
    /// The loop's turn on a control plane past its first minute, or within it.
    Turn(bool),
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let step = prop_oneof![
        6 => Just(Step::OldSays),
        1 => Just(Step::OldNamesNone),
        1 => Just(Step::OldCalls),
        1 => (0..NAMES.len()).prop_map(Step::Issued),
        3 => Just(Step::NewSays),
        4 => (1u64..29).prop_map(Step::Passes),
        1 => prop_oneof![Just(30u64), Just(60), Just(181), Just(12 * 60 * 60), Just(24 * 60 * 60)].prop_map(Step::Passes),
        4 => any::<bool>().prop_map(Step::Turn),
    ];
    proptest::collection::vec(step, 0..60)
}

proptest! {
    /// `EndsWhereCertified`: a move is led only where the new server has every certificate, the old one's agent has gone
    /// quiet or silent, or a day is over; and the last two never in a control plane's first minute. `MoveEnds` and
    /// `DeadLeadsNobody`: a turn at which any of these is so leaves no move waiting.
    #[test]
    fn a_move_is_led_as_the_model_leads_it(steps in steps()) {
        let (world, docs) = switched();
        let booked = world.clock.now();
        let since = |at: Timestamp| world.clock.now().since(at);
        // `switched` had both call, and neither say a word.
        let (mut old_called, mut old_said) = (booked, None::<Timestamp>);
        // Whether that word named the app's certificates.
        let mut named = false;
        let mut has = [false; 2];
        // What srv_2 said last: which it had, and when.
        let mut new_said: Option<([bool; 2], Timestamp)> = None;
        for step in steps {
            let waited = world.led_at(&docs).is_none();
            let mut turn = None;
            match step {
                Step::OldSays => {
                    world.says("srv_1", NAMES.map(active).to_vec());
                    old_called = world.clock.now();
                    (old_said, named) = (Some(old_called), true);
                }
                Step::OldNamesNone => {
                    world.says("srv_1", vec![active("blog.example.com")]);
                    old_called = world.clock.now();
                    (old_said, named) = (Some(old_called), false);
                }
                Step::OldCalls => {
                    world.connected("srv_1", 4096);
                    old_called = world.clock.now();
                }
                Step::Issued(name) => has[name] = true,
                Step::NewSays => {
                    new_said = Some((has, world.clock.now()));
                    let of = NAMES.iter().zip(has).filter(|(_, has)| *has).map(|(name, _)| active(name));
                    world.says("srv_2", of.collect());
                    turn = Some(false);
                }
                Step::Passes(seconds) => world.clock.advance(Duration::from_secs(seconds)),
                Step::Turn(past_its_first_minute) => {
                    world.lead(if past_its_first_minute { LedBy::Anything } else { LedBy::Certificates });
                    turn = Some(past_its_first_minute);
                }
            }
            let heard = |at: Timestamp| since(at) <= Duration::from_secs(3 * 60);
            let old_speaks = old_said.is_some_and(heard) && since(old_called) < failover::FAIL_AFTER;
            let new_has_all = new_said.is_some_and(|(all, at)| {
                all == [true; 2] && since(at) < failover::FAIL_AFTER
            });
            let certified = old_speaks && named && new_has_all;
            // It says so by a table that has the switch, which was as the move was booked here.
            let has_none = !named && old_said.is_some_and(|at| at.since(booked) >= Duration::from_secs(60));
            let may = match turn {
                None => false,
                Some(false) => certified,
                Some(true) => certified || has_none || !old_speaks || (named && since(booked) >= LEAD_DEADLINE),
            };
            let waits = world.led_at(&docs).is_none();
            prop_assert_eq!(waits, waited && !may, "{:?}", step);
            if waited && !waits && old_speaks && !has_none && since(booked) < LEAD_DEADLINE {
                prop_assert_eq!(has, [true; 2], "led to a server without a certificate");
            }
        }
    }
}

/// `NeverUntold` and `DueIsTold`: visitors led to a server without a certificate, and a team never told why they see an
/// error, is what a lead saved before its entry came to when the log failed in between.
#[test]
fn a_move_whose_entry_cannot_be_written_is_not_led_until_it_can_be() {
    let (world, docs) = switched();
    world.clock.advance(LEAD_DEADLINE);
    world.says("srv_1", vec![active(NAMES[0])]);
    world.says("srv_2", vec![]);
    let told = || world.log().iter().filter(|entry| entry.contains("visitors")).count();
    let turn = || {
        let waiting = block_on(world.leading().waiting(None)).unwrap();
        block_on(world.leading().lead(&waiting, &world.words(), LedBy::Anything))
    };
    world.activity.refuse_for(&world.team);
    assert!(matches!(turn(), Err(MoveError::Unavailable(_))));
    assert_eq!((world.led_at(&docs), told()), (None, 0), "its visitors stay where there is a certificate");
    world.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    assert!(turn().unwrap());
    assert_eq!((world.led_at(&docs), told()), (Some(world.clock.now()), 1));
    assert!(!turn().unwrap());
    assert_eq!(told(), 1, "once");
}
