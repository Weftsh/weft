//! A team's own id can hold its GitHub login, so it leaves in no field and no text (decision 0252).

use super::*;

/// What PostHog knows a team by (decision 0028).
const KNOWN_BY: &str = "anon_8259e12ba6d5fdb502b15dd7";

#[test]
fn a_teams_own_id_is_replaced_wherever_it_stands() {
    let longest = format!("team_gh_{}", "a".repeat(39));
    becomes(&[
        ("team_gh_alice", "[team]"),
        ("team_default is behind, team_gh_mona-lisa: too", "[team] is behind, [team]: too"),
        ("no bucket of team_gh_alice's.", "no bucket of [team]."),
        ("team=team_gh_alice&x=1 (team_4x7k)", "team=[team]&x=1 ([team])"),
        ("no key db/team_gh_alice/bak_1", "no key db/[team]/bak_1"),
        // What it is joined to is part of a host's name, or as long as a key.
        ("no key marketplace/team_gh_alice/db/bak_1.dump", "no key [token]"),
        (&longest, "[team]"),
        // As a URL writes it.
        ("no key team%5Fgh%5Falice%2Fdb", "no key [team]%2Fdb"),
        // In doubt, more.
        ("no steam_engine", "no s[team]"),
        ("the team is behind, its team-mates too", "the team is behind, its team-mates too"),
    ]);
}

#[test]
fn a_teams_own_id_leaves_in_no_field_of_ids_and_what_posthog_knows_it_by_does() {
    let longest = format!("team_gh_{}", "a".repeat(39));
    for name in HOLD_IDS {
        for id in ["team_default", "team_gh_mona-lisa", &longest] {
            assert_eq!(field(name, id).as_deref(), Some("[team]"), "{name}");
        }
        assert_eq!(field(name, "prj_team_gh_alice").as_deref(), Some("prj_[team]"), "{name}");
        assert_eq!(field(name, KNOWN_BY).as_deref(), Some(KNOWN_BY), "{name}");
    }
    let mut asked = line("", Vec::new());
    asked.request_id = Some("team_gh_alice".to_owned());
    assert_eq!(asked.leaving().request_id(), Some("[team]"));
}

#[test]
fn a_teams_own_id_beside_what_else_is_replaced_leaves_nothing_of_either_and_is_clean_at_once() {
    for (text, out) in [
        ("team_gh_alice\"hunter2\"", "[team][quoted]"),
        ("\"hunter2\"team_gh_alice", "[quoted][team]"),
        ("team_gh_alice'hunter2'", "[team]"),
        ("\"team_gh_alice", "[quoted]"),
        ("https://shop.example/team_gh_alice?a=1 failed", "[url] failed"),
        ("team_gh_alice:https://shop.example", "[team]:[url]"),
        ("team_gh_alice@example.com", "[team]"),
        ("ada@example.com,team_gh_alice", "[email],[team]"),
        ("team_gh_alice.example.com", "[team]"),
        ("team_bearer hunter2", "[team] [token]"),
        ("team_weft_a=hunter2", "[team]=[token]"),
        ("[team] and team_gh_alice", "[team] and [team]"),
    ] {
        let once = message(text);
        assert_eq!(once, out, "{text:?}");
        assert_eq!(message(&once), once, "{text:?} again");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn a_teams_own_id_is_never_in_what_comes_out(
        before in any_text(), login in "[a-z0-9]([a-z0-9-]{0,37}[a-z0-9])?", mark in "_|%5F|%5f", after in any_text(),
    ) {
        let once = message(&format!("{before}team{mark}gh{mark}{login}{after}"));
        prop_assert!(!once.contains("team_") && !once.contains(&format!("gh{mark}")), "{once:?}");
        prop_assert_eq!(message(&once), once);
    }
}
