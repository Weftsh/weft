//! Which apps a turn hands on as short of memory for want of a server, and what it says of each.

use super::*;
use crate::moving_for_memory::StillShort;

/// What else than servers keeps shop where it is, and how that comes about.
type Kept = (&'static str, fn(&mut Waits));

impl Waits {
    /// Each app a turn hands on now, with the servers that cancelled a move of it. It books none.
    fn hands_on(&self, case: &str) -> Vec<(String, Vec<String>)> {
        let made = self.room_made(&self.world.ids);
        assert!(!made.booked, "{case}");
        told(&made)
    }

    fn no_other_has_room(&self) {
        for id in ["srv_2", "srv_3"] {
            self.has(id, 700);
        }
    }
}

fn told(made: &RoomMade) -> Vec<(String, Vec<String>)> {
    let to = |cancelled: &[Move]| cancelled.iter().map(|m| m.to.to_string()).collect();
    made.still_short.iter().map(|s| (s.placed.project.to_string(), to(&s.cancelled))).collect()
}

fn alone(app: &str) -> Vec<(String, Vec<String>)> {
    vec![(app.to_owned(), Vec::new())]
}

#[test]
fn an_app_that_finds_no_server_with_room_is_handed_on_with_where_it_is() {
    let waits = short();
    waits.no_other_has_room();
    assert_eq!(waits.hands_on("no deploy waits"), []);
    waits.deploys("shop", "main");
    let made = waits.room_made(&waits.world.ids);
    let placed = block_on(waits.world.servers.placements()).unwrap().remove(0);
    assert_eq!((placed.project.as_str(), placed.server.as_str()), ("shop", "srv_1"));
    assert_eq!(made.still_short, [StillShort { placed, cancelled: Vec::new() }]);
    waits.says("shop", "1200");
    assert_eq!(waits.hands_on("it fits where it runs"), []);
}

#[test]
fn an_app_is_handed_on_with_the_moves_cancelled_since_its_newest_deploy_was_made() {
    let waits = short();
    waits.world.runs("docs", "srv_3");
    waits.deploys("shop", "main");
    assert!(waits.turn());
    waits.cannot_stage();
    assert_eq!(waits.hands_on("cancelled"), [("shop".to_owned(), vec!["srv_2".to_owned()])]);
    waits.no_other_has_room();
    waits.deploys("shop", "main");
    assert_eq!(waits.hands_on("deployed again"), alone("shop"));
}

#[test]
fn an_app_that_something_else_than_servers_keeps_is_not_handed_on() {
    let kept: [Kept; 4] = [
        ("taken down", |w| {
            let (by, at) = (TakenDownBy::Operator, w.world.clock.now());
            let down = Takedown { project: w.project("shop").id, by, reason: "phishing".to_owned(), at };
            block_on(w.abuse.take_down(&down)).unwrap();
        }),
        ("pinned", |w| {
            let apex = CustomDomain::parse("shop.example", &[]).unwrap();
            block_on(w.world.domains.add(&w.project("shop").id, &apex)).unwrap();
        }),
        ("only its server has its build", |w| w.goes_live("shop", None)),
        ("whether another can get its build cannot be told", |w| {
            w.goes_live("shop", None);
            w.world.bucket = InBucket::Unknown;
        }),
    ];
    for (case, keep) in kept {
        let mut waits = short();
        waits.no_other_has_room();
        waits.deploys("shop", "main");
        assert_eq!(waits.hands_on(case), alone("shop"), "not yet {case}");
        keep(&mut waits);
        assert_eq!(waits.hands_on(case), [], "{case}");
    }
}

#[test]
fn an_app_whose_move_this_turn_books_is_not_handed_on_and_one_that_waits_for_it_is() {
    let waits = short();
    waits.runs_live("blog", Some("a"));
    waits.says("blog", "2048");
    waits.deploys("shop", "main");
    waits.deploys("blog", "main");
    let made = waits.room_made(&waits.world.ids);
    assert!(made.booked);
    assert_eq!(waits.moves(), [a_move("shop", "srv_2", MovePhase::Booked)]);
    assert_eq!(told(&made), alone("blog"));
}

/// Its move may be cancelled before the next turn: then the list would have it with no cancelled move, and a server would
/// be added for it (decision 1679).
#[test]
fn an_app_is_not_handed_on_while_it_moves() {
    let waits = short();
    waits.deploys("shop", "main");
    assert!(waits.turn());
    assert_eq!(waits.hands_on("booked by the turn before"), []);
    waits.says("shop", "9000");
    assert_eq!(waits.hands_on("and no server has what it needs since"), []);
}

#[test]
fn an_app_whose_booking_the_store_refuses_is_handed_on() {
    let waits = short();
    waits.deploys("shop", "main");
    let made = waits.room_made(&DrainsMeanwhile(&waits.world));
    assert!(!made.booked);
    assert_eq!(told(&made), alone("shop"));
}

/// shop's deploy waited longer, and what its production serves does not read back: nothing is booked for it, nor is a
/// server wanted for it, and blog moves. Once the row reads, shop is looked at as any other.
#[test]
fn an_app_whose_production_does_not_read_back_waits_and_the_next_moves() {
    let waits = short();
    waits.runs_live("blog", Some("a"));
    waits.says("blog", "2048");
    waits.deploys("shop", "main");
    waits.deploys("blog", "main");
    let shop = waits.project("shop").id;
    waits.world.deployments.unread_alias(&shop, true);
    let made = waits.room_made(&waits.world.ids);
    assert_eq!((made.booked, told(&made)), (true, Vec::new()));
    assert_eq!(waits.moves(), [a_move("blog", "srv_2", MovePhase::Booked)]);
    waits.world.deployments.unread_alias(&shop, false);
    assert_eq!(waits.hands_on("it reads").first(), alone("shop").first(), "it waits for blog's move now");
}

#[test]
fn a_store_that_does_not_answer_fails_the_turn_and_books_nothing() {
    let waits = short();
    waits.deploys("shop", "main");
    waits.world.deployments.fail_reads(true);
    let failed = waits.tries_to_make_room(&waits.world.ids).unwrap_err().to_string();
    assert!(failed.contains("the connection was lost"), "{failed}");
    assert_eq!(waits.moves(), []);
}
