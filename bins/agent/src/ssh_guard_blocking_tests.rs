//! Whom the SSH guard shuts out by what the journal says, for how long, and what it reports of that.

use super::super::journal::tests::sign_in;
use super::*;

const MINUTE: u64 = 60;
const DAY: u64 = 24 * 60 * MINUTE;

#[test]
fn shuts_out_who_fails_five_times_in_ten_minutes_for_ten_minutes_and_says_how_many_but_not_who() {
    let server = Server::made();
    let mut guard = server.guard();
    server.looks(&mut guard, 0, 0);
    server.logs(&failure(GUESSER), 1..=4);
    server.logs(&failure("2001:db8:1:2::1"), 1..=4);
    server.looks(&mut guard, 5, 5);
    assert_eq!((server.blocked(), server.report()), (vec![], Some((true, 0))), "four");
    server.logs(&failure(GUESSER), [8]);
    server.logs(&failure("2001:db8:1:2::9"), [10]);
    server.looks(&mut guard, 10, 10);
    assert_eq!(server.blocked(), ["203.0.113.7 598s", "2001:db8:1:2::/64 600s"]);
    assert_eq!(server.report(), Some((true, 2)));
    let report = server.at("run/weft-runtime/ssh-guard.json");
    let text = std::fs::read_to_string(&report).unwrap();
    let said = format!(r#"{{"on":true,"blocked":2,"written_at":{}}}"#, at(10).as_millis());
    assert_eq!(text, said, "how many, and never which");
    assert_eq!(std::fs::metadata(&report).unwrap().permissions().mode() & 0o777, 0o644);
    server.looks(&mut guard, 15, 605);
    assert_eq!(server.report(), Some((true, 2)));
    server.looks(&mut guard, 608, 608);
    assert_eq!(server.report(), Some((true, 1)), "over by itself");
}

#[test]
fn never_shuts_out_an_address_somebody_signed_in_from_in_the_last_seven_days() {
    let server = Server::made();
    server.logs(&sign_in(GUESSER), [0]);
    server.logs(&sign_in("198.51.100.1"), [DAY]);
    let mut guard = server.guard();
    server.logs(&failure(GUESSER), 7 * DAY + 1..7 * DAY + 11);
    server.logs(&failure("198.51.100.1"), 7 * DAY + 1..7 * DAY + 11);
    server.looks(&mut guard, 7 * DAY + 20, 7 * DAY + 20);
    assert_eq!(server.blocked(), ["203.0.113.7 585s"], "only who signed in longer ago");
}

#[test]
fn blocks_nobody_and_says_why_once_while_the_journal_cannot_be_read_and_tries_again() {
    let server = Server::made();
    let mut guard = server.guard();
    server.logs(&sign_in("198.51.100.1"), [0]);
    server.logs(&failure("198.51.100.1"), 1..=10);
    server.logs(&failure(GUESSER), 1..=10);
    for (from, missing, why) in
        [(20, "journalctl", "journalctl is not installed"), (100, "journal", "this server keeps no journal")]
    {
        let kept = std::fs::read(server.at(missing)).unwrap();
        server.remove(missing);
        assert_eq!(server.looks(&mut guard, from, from + 50), [why]);
        assert_eq!(server.guarded().as_deref(), Some("22, 2222"));
        assert_eq!((server.blocked(), server.report()), (vec![], None), "neither on nor off");
        std::fs::write(server.at(missing), kept).unwrap();
        script(server.dir.path(), "journalctl", JOURNALCTL);
        if missing == "journalctl" {
            guard = server.guard();
        }
    }
    assert_eq!(server.looks(&mut guard, 155, 155), [""; 0]);
    assert_eq!((server.blocked(), server.report()), (vec!["203.0.113.7 450s".to_owned()], Some((true, 1))));
}

#[test]
fn a_sign_in_that_works_ends_the_block_of_its_address_and_no_other() {
    let server = Server::made();
    let mut guard = server.guard();
    server.logs(&failure(GUESSER), [0; 5]);
    server.logs(&failure("2001:db8:1:2::1"), [0; 5]);
    server.logs(&failure("198.51.100.1"), [0; 5]);
    server.looks(&mut guard, 0, 0);
    assert_eq!(server.blocked().len(), 3);
    server.logs(&sign_in(GUESSER), [3]);
    server.logs(&sign_in("2001:db8:1:2::1"), [3]);
    assert_eq!(server.looks(&mut guard, 5, 5), [""; 0]);
    assert_eq!((server.blocked(), server.report()), (vec!["198.51.100.1 600s".to_owned()], Some((true, 1))));
    server.logs(&failure(GUESSER), [6; 9]);
    server.looks(&mut guard, 10, 10);
    server.looks(&mut server.guard(), 15, 15);
    assert_eq!(server.blocked(), ["198.51.100.1 585s"], "nor after a restart");
}

#[test]
fn after_a_restart_a_block_lasts_for_what_is_left_of_it_also_in_a_table_that_had_to_be_made_again() {
    let server = Server::made();
    server.logs(&failure("198.51.100.1"), [0; 5]);
    server.logs(&failure(GUESSER), [5 * MINUTE; 5]);
    let mut guard = server.guard();
    server.looks(&mut guard, 5 * MINUTE, 5 * MINUTE);
    assert_eq!(server.blocked(), ["198.51.100.1 300s", "203.0.113.7 600s"]);
    // Stopped for six minutes: the first block is over, and the second has four left.
    let mut guard = server.guard();
    server.looks(&mut guard, 11 * MINUTE, 11 * MINUTE);
    assert_eq!((server.blocked(), server.report()), (vec!["203.0.113.7 240s".to_owned()], Some((true, 1))));
    server.remove("chain");
    server.remove("set");
    assert_eq!(server.looks(&mut guard, 11 * MINUTE + 5, 12 * MINUTE), [""; 0]);
    let blocked = server.blocked();
    assert!(blocked == ["203.0.113.7 200s"] || blocked == ["203.0.113.7 195s"], "{blocked:?}");
}

#[test]
fn has_a_table_back_at_once_where_somebody_new_is_to_be_blocked() {
    let server = Server::made();
    let mut guard = server.guard();
    server.looks(&mut guard, 0, 0);
    server.remove("chain");
    server.logs(&failure(GUESSER), [1; 5]);
    assert_eq!(server.looks(&mut guard, 5, 5).len(), 1);
    assert_eq!(server.report(), None, "the rules are not loaded");
    assert_eq!(server.looks(&mut guard, 10, 10), [""; 0]);
    assert_eq!((server.blocked(), server.report()), (vec!["203.0.113.7 591s".to_owned()], Some((true, 1))));
}

#[test]
fn turned_off_and_on_again_it_counts_anew_also_after_a_restart_and_when_it_never_saw_the_off() {
    let server = Server::connected();
    server.choose(0, "on");
    server.logs(&failure(GUESSER), [1; 5]);
    let mut guard = server.guard();
    server.looks(&mut guard, 5, 5);
    assert_eq!(server.blocked(), ["203.0.113.7 596s"]);
    server.choose(10, "off");
    server.looks(&mut guard, 10, 20);
    let reads = std::fs::read_to_string(server.at("reads")).unwrap();
    server.looks(&mut guard, 25, 40);
    assert_eq!(std::fs::read_to_string(server.at("reads")).unwrap(), reads, "the journal is not read");
    assert_eq!((server.guarded(), server.report()), (None, Some((false, 0))));
    server.choose(41, "on");
    server.looks(&mut guard, 45, 45);
    assert_eq!((server.blocked(), server.report()), (vec![], Some((true, 0))));
    server.looks(&mut server.guard(), 50, 50);
    assert_eq!(server.blocked(), [""; 0], "nor after a restart");

    server.logs(&failure(GUESSER), [51; 5]);
    server.looks(&mut guard, 55, 55);
    assert_eq!(server.blocked().len(), 1);
    // Off and on between two looks, and then while the service is stopped.
    server.choose(58, "on");
    server.looks(&mut guard, 60, 60);
    assert_eq!(server.blocked(), [""; 0]);
    server.logs(&failure(GUESSER), [61; 5]);
    server.looks(&mut guard, 65, 65);
    assert_eq!(server.blocked().len(), 1);
    server.choose(68, "on");
    server.looks(&mut server.guard(), 70, 70);
    assert_eq!(server.blocked(), [""; 0]);
}

#[test]
fn says_off_only_once_the_table_is_gone() {
    let server = Server::connected();
    server.choose(0, "on");
    server.looks(&mut server.guard(), 0, 0);
    // Its root takes the choice away while the service is stopped, and nft does not work.
    server.remove("ssh-guard");
    server.program("nft", "echo 'Error: Operation not permitted' >&2; exit 1");
    let mut guard = server.guard();
    assert_eq!(server.looks(&mut guard, 5, 5).len(), 1);
    assert_eq!(server.report(), None);
    server.program("nft", NFT);
    server.looks(&mut guard, 10, 60);
    assert_eq!((server.guarded(), server.report()), (None, Some((false, 0))));
}
