//! What waits for a server, by how much memory one that Weft made would have (decision 1678).

use super::*;

/// How much memory waits for a server of `new_server_mb` where `jobs` do, of `projects`, and shop's production with
/// `stranded_mb` on a failed server; no other server has room.
fn waits_mb(jobs: &[Job], projects: &[Project], stranded_mb: Option<u64>, new_server_mb: Option<u64>) -> u64 {
    let records = [record("srv_dead", 8192, &["prod"], 60_000), record("srv_a", 100, &["prod"], 0)];
    let stranded: Vec<Placement> = stranded_mb.map(|mb| shop_on("srv_dead", mb)).into_iter().collect();
    let whereabouts = Whereabouts { placements: stranded.clone(), ..Whereabouts::default() };
    let waiting = Waiting { jobs, projects, stranded: &stranded, grown: None, new_server_mb };
    pool_of(LIMIT, &[], &records, &whereabouts, None, waiting, NOW).waiting_mb
}

#[test]
fn a_new_app_waits_for_a_server_only_where_one_would_hold_its_figure() {
    let projects = [project_with("new1", "2048")];
    for (new_server_mb, waiting_mb, why) in [
        (Some(2047), 0, "one megabyte too little"),
        (Some(2048), 2048, "exactly its figure"),
        (Some(4096), 2048, "more than its figure"),
        (None, 2048, "nobody knows how large it would be"),
    ] {
        assert_eq!(waits_mb(&new_productions(1), &projects, None, new_server_mb), waiting_mb, "{why}");
    }
}

/// The failover starts it with less rather than not at all, on a new server too.
#[test]
fn a_failed_servers_app_waits_with_what_it_would_get_on_a_new_server() {
    for (new_server_mb, waiting_mb, why) in [
        (Some(2048), 2048, "all it had"),
        (Some(2047), 512, "what every production gets"),
        (Some(512), 512, "exactly that"),
        (Some(511), 0, "not even that"),
        (None, 2048, "nobody knows how large it would be"),
    ] {
        assert_eq!(waits_mb(&[], &[], Some(2048), new_server_mb), waiting_mb, "{why}");
    }
}

#[test]
fn of_two_new_apps_only_the_one_a_new_server_would_hold_waits() {
    let projects = [project_with("new1", "8192"), project_with("new2", "1024")];
    assert_eq!(waits_mb(&new_productions(2), &projects, None, Some(3584)), 1024);
    assert_eq!(waits_mb(&new_productions(2), &projects, None, None), 8192 + 1024);
}
