use serde_json::json;

use super::*;

const MINUTE: u64 = 60_000;
/// When the release was taken, and the first call on it answered.
const TAKEN: u64 = 1_000_000;
const CALLED: u64 = TAKEN + 5_000;

fn app(project: &str, revision: &str) -> Served {
    let host = format!("{project}.weft.test");
    Served { project: project.to_owned(), revision: revision.to_owned(), host }
}

/// The note of a server that took 1.4.0 and called in, whose shop and blog answered before.
fn note() -> Note {
    let mut note = Note::before("1.4.0", TAKEN, [app("shop", "rev_1"), app("blog", "rev_1")]);
    note.called_in(CALLED);
    note
}

/// Which projects are said at `now`, with both apps still served.
fn said(note: &Note, now: u64) -> Vec<String> {
    let here = [app("shop", "rev_1"), app("blog", "rev_1")];
    let said = note.silent("1.4.0", now, &here);
    said.map(|said| said.projects.iter().cloned().map(Into::into).collect()).unwrap_or_default()
}

#[test]
fn an_app_that_has_not_answered_for_ten_minutes_is_said_until_it_answers() {
    let (mut note, shop) = (note(), app("shop", "rev_1"));
    for minute in 0..10 {
        assert!(!note.saw(&shop, Saw::Silent, CALLED + minute * MINUTE), "minute {minute}");
        assert!(said(&note, CALLED + minute * MINUTE).is_empty());
    }
    assert!(note.saw(&shop, Saw::Silent, CALLED + 10 * MINUTE), "the look that makes it one");
    assert!(!note.saw(&shop, Saw::Silent, CALLED + 11 * MINUTE), "told of once");
    assert_eq!(said(&note, CALLED + 11 * MINUTE), ["shop"]);
    note.saw(&shop, Saw::Answers, CALLED + 12 * MINUTE);
    assert!(said(&note, CALLED + 12 * MINUTE).is_empty());
    // And the ten minutes begin again.
    note.saw(&shop, Saw::Silent, CALLED + 13 * MINUTE);
    note.saw(&shop, Saw::Silent, CALLED + 22 * MINUTE);
    assert!(said(&note, CALLED + 22 * MINUTE).is_empty());
    note.saw(&shop, Saw::Silent, CALLED + 23 * MINUTE);
    assert_eq!(said(&note, CALLED + 23 * MINUTE), ["shop"]);
}

#[test]
fn an_app_is_said_only_at_a_look_it_did_not_answer() {
    let (mut note, shop) = (note(), app("shop", "rev_1"));
    note.saw(&shop, Saw::Answers, CALLED);
    // The agent was away for a quarter of an hour: the first look after it is the first the app did not answer.
    assert!(!note.saw(&shop, Saw::Silent, CALLED + 15 * MINUTE));
    assert!(said(&note, CALLED + 15 * MINUTE).is_empty());
    // Time that passes without a look says nothing either.
    assert!(said(&note, CALLED + 40 * MINUTE).is_empty());
}

#[test]
fn looks_for_an_hour_from_the_first_call_and_a_later_call_begins_no_other() {
    let mut note = Note::before("1.4.0", TAKEN, [app("shop", "rev_1")]);
    assert!(!note.looks(CALLED) && !note.is_over(CALLED + 2 * LOOKED_FOR_MS), "it has not called in");
    note.called_in(CALLED);
    note.called_in(CALLED + 30 * MINUTE);
    let last = CALLED + 60 * MINUTE - 1;
    note.saw(&app("shop", "rev_1"), Saw::Silent, CALLED);
    note.saw(&app("shop", "rev_1"), Saw::Silent, last);
    assert!(note.looks(last) && !note.is_over(last));
    assert_eq!(said(&note, last), ["shop"]);
    assert!(!note.looks(last + 1) && note.is_over(last + 1));
    assert!(said(&note, last + 1).is_empty(), "the hour is over");
}

#[test]
fn an_app_asleep_at_a_look_or_no_longer_served_never_counts_again() {
    let (shop, blog) = (app("shop", "rev_1"), app("blog", "rev_1"));
    let gone: [fn(&mut Note); 2] = [
        |note| {
            note.saw(&app("shop", "rev_1"), Saw::Asleep, CALLED + 5 * MINUTE);
        },
        // Deployed again.
        |note| note.keep(&[app("shop", "rev_2"), app("blog", "rev_1")]),
    ];
    for goes in gone {
        let mut note = note();
        for app in [&shop, &blog] {
            note.saw(app, Saw::Silent, CALLED);
        }
        goes(&mut note);
        assert!(!note.names(&shop) && note.names(&blog));
        for app in [&shop, &blog] {
            note.saw(app, Saw::Silent, CALLED + 10 * MINUTE);
        }
        assert_eq!(said(&note, CALLED + 10 * MINUTE), ["blog"]);
    }
}

#[test]
fn says_nothing_of_an_app_deployed_again_since_the_last_look_nor_of_another_release() {
    let mut note = note();
    for at in [CALLED, CALLED + 10 * MINUTE] {
        note.saw(&app("shop", "rev_1"), Saw::Silent, at);
    }
    let now = CALLED + 10 * MINUTE;
    assert!(note.silent("1.4.0", now, &[app("shop", "rev_1")]).is_some());
    assert_eq!(note.silent("1.4.0", now, &[app("shop", "rev_2")]), None);
    assert_eq!(note.silent("1.3.0", now, &[app("shop", "rev_1")]), None);
}

#[test]
fn names_each_project_once_and_no_more_than_a_call_may() {
    // `MOST_NAMED` of the contract.
    const MOST: usize = 100;
    let revisions = ["rev_1", "rev_2"];
    let many: Vec<Served> =
        (0..=MOST).flat_map(|n| revisions.map(|revision| app(&format!("prj_{n:03}"), revision))).collect();
    let mut note = Note::before("1.4.0", TAKEN, many.clone());
    note.called_in(CALLED);
    for at in [CALLED, CALLED + 10 * MINUTE] {
        for app in &many {
            note.saw(app, Saw::Silent, at);
        }
    }
    let said = note.silent("1.4.0", CALLED + 10 * MINUTE, &many).unwrap();
    let named: Vec<String> = said.projects.iter().cloned().map(Into::into).collect();
    assert_eq!(named.len(), MOST);
    assert_eq!(named[..2], ["prj_000", "prj_001"]);
}

#[test]
fn an_app_is_served_once_for_each_revision_and_not_while_it_moves_or_is_private() {
    let route = |host: &str, project: &str, revision: &str| json!({"host": host, "project": project, "revision": revision, "environment": "preview"});
    let mut leaving = route("idea--docs.weft.test", "docs", "rev_1");
    leaving["moving"] = json!({"part": "leaving", "id": "mov_1"});
    let table = json!({
        "routes": [
            route("shop.weft.test", "shop", "rev_1"),
            route("shop.example.com", "shop", "rev_1"),
            route("idea--shop.weft.test", "shop", "rev_2"),
            route("docs.weft.test", "docs", "rev_1"),
            leaving,
        ],
        "private": [route("vault.weft.test", "vault", "rev_1")],
    });
    let served = served(&serde_json::from_value(table).unwrap());
    let hosts: Vec<&str> = served.iter().map(|app| app.host.as_str()).collect();
    assert_eq!(hosts, ["shop.weft.test", "idea--shop.weft.test"]);
}
