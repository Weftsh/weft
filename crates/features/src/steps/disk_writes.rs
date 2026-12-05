//! `disk-writes.feature`: what an app wrote to its server's disk, measured by the agent beside it (decision 0082).

use cucumber::{given, then};

use crate::world::Weft;

/// An app that writes "hello" into each of `paths` (under its own folder) as it starts, before it serves.
#[given(regex = r#"^the repository (\S+) is an app that writes ("[^"]+"(?: and "[^"]+")*) as it starts$"#)]
fn an_app_that_writes(world: &mut Weft, repo: String, paths: String) {
    let paths: Vec<&str> = paths.split(" and ").map(|path| path.trim_matches('"')).collect();
    let mut files = crate::steps::apps::app_files("hello");
    let writes = format!(
        "import os\nfor path in {paths:?}:\n    os.makedirs(os.path.dirname(path) or \".\", exist_ok=True)\n    \
         open(path, \"w\").write(\"hello\")\n"
    );
    if let Some((_, server)) = files.iter_mut().find(|(name, _)| name == "server.py") {
        server.insert_str(0, &writes);
    }
    world.repository = Some((repo, files));
}

/// The first deployment `--json` listed.
fn first_deployment(world: &Weft) -> serde_json::Value {
    let listed: serde_json::Value = serde_json::from_str(&world.last().stdout).expect("not JSON");
    listed.get(0).cloned().expect("no deployment listed")
}

#[then(
    regex = r#"^its first deployment wrote (\d+) files? to its server's disk, in ("[^"]+"(?: and "[^"]+")*)$"#
)]
fn wrote_to_disk(world: &mut Weft, files: u64, places: String) {
    let deployment = first_deployment(world);
    let writes = &deployment["disk_writes"];
    let places: Vec<&str> = places.split(" and ").map(|place| place.trim_matches('"')).collect();
    assert_eq!(writes["files"].as_u64(), Some(files), "{deployment}");
    assert_eq!(writes["places"], serde_json::json!(places), "{deployment}");
}

#[then("its first deployment says nothing of its server's disk")]
fn says_nothing_of_disk(world: &mut Weft) {
    let deployment = first_deployment(world);
    assert_eq!(deployment["status"], "ready", "{deployment}");
    assert!(deployment.get("disk_writes").is_none(), "{deployment}");
}
