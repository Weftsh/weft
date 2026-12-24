use super::super::{QUIET_SECONDS, SOAK_SECONDS};
use super::*;

fn server(n: u32) -> ServerId {
    ServerId::parse(&format!("srv_{n}")).unwrap()
}

fn team(n: u32) -> TeamId {
    TeamId::parse(&format!("team_{n}")).unwrap()
}

/// The word of srv_1 of team 1, once each of `took` took 1.4.0.
fn told(took: &[(u32, u32)]) -> String {
    let mut rollout = Rollout::new("1.4.0", 0);
    for (id, of) in took {
        rollout.took((&server(*id), &team(*of)), "1.3.0", 100);
    }
    rollout.broke_apps((&server(1), &team(1)), &["shop"], 1).0
}

const ALONE: &str = "srv_1 goes back to the Weft release it ran before 1.4.0";

#[test]
fn says_that_the_teams_other_servers_go_back_where_another_took_the_release() {
    let all = format!("{ALONE}, and so do the team's other servers on 1.4.0");
    assert_eq!(told(&[(1, 1), (2, 1)]), all);
    assert_eq!(told(&[(1, 1)]), ALONE);
    assert_eq!(told(&[(1, 1), (2, 2)]), ALONE, "another team's is not the team's");
}

/// Nobody is sent back with one that took the release once the rollout had finished.
#[test]
fn says_that_it_goes_back_alone_in_a_finished_rollout() {
    let mut rollout = Rollout::new("1.4.0", 0);
    rollout.took((&server(2), &team(1)), "1.3.0", 100);
    rollout.heard(&server(2), "1.4.0", None, 100);
    let moved = rollout.moves([]);
    rollout.settle(&moved, 100 + SOAK_SECONDS);
    rollout.took((&server(1), &team(1)), "1.3.0", 100 + 2 * SOAK_SECONDS + 2 * QUIET_SECONDS);
    assert!(rollout.finished_at.is_some());
    assert_eq!(rollout.broke_apps((&server(1), &team(1)), &["shop"], 1).0, ALONE);
}

#[test]
fn names_at_most_five_apps_and_counts_the_rest() {
    let named = ["shop", "api", "docs", "blog", "admin", "help", "jobs", "mail"];
    for (names, apps, which) in [
        (1, 1, "shop answered before it took 1.4.0, and has"),
        (2, 2, "shop and api answered before it took 1.4.0, and have"),
        (3, 3, "shop, api and docs answered before it took 1.4.0, and have"),
        (5, 5, "shop, api, docs, blog and admin answered before it took 1.4.0, and have"),
        (6, 6, "shop, api, docs, blog, admin and 1 more answered before it took 1.4.0, and have"),
        (8, 8, "shop, api, docs, blog, admin and 3 more answered before it took 1.4.0, and have"),
        (1, 2, "shop and 1 more answered before it took 1.4.0, and have"),
        (2, 5, "shop, api and 3 more answered before it took 1.4.0, and have"),
        (0, 1, "1 app answered before it took 1.4.0, and has"),
        (0, 2, "2 apps answered before it took 1.4.0, and have"),
    ] {
        let (_, why) = Rollout::new("1.4.0", 0).broke_apps((&server(1), &team(1)), &named[..names], apps);
        assert_eq!(why, format!("{which} not for ten minutes since"));
    }
}
