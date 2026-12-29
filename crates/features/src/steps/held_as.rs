//! `app-memory.feature`: which of a project's two memory settings each listed deployment is held to.

use cucumber::then;

use crate::world::Weft;

/// The deployments of `branch` that `--json` listed.
fn listed(world: &Weft, branch: &str) -> Vec<serde_json::Value> {
    let listed: Vec<serde_json::Value> = serde_json::from_str(&world.last().stdout).expect("not JSON");
    let its: Vec<_> = listed.into_iter().filter(|one| one["branch"] == branch).collect();
    assert!(!its.is_empty(), "no deployment of {branch} listed");
    its
}

#[then(regex = r"^every listed deployment of (\S+) runs as production, and only one is production's$")]
fn all_run_as_production(world: &mut Weft, branch: String) {
    let its = listed(world, &branch);
    assert!(its.len() > 1, "one deployment tells nothing of the others: {its:?}");
    assert!(its.iter().all(|one| one["runs_as_production"] == true), "{its:?}");
    assert_eq!(its.iter().filter(|one| one["production"] == true).count(), 1, "{its:?}");
}

#[then(regex = r"^no listed deployment of (\S+) runs as production$")]
fn none_runs_as_production(world: &mut Weft, branch: String) {
    let its = listed(world, &branch);
    assert!(its.iter().all(|one| one.get("runs_as_production").is_none()), "{its:?}");
}
