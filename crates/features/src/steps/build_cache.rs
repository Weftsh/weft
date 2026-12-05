//! `build-cache.feature`: what a project's builds keep for the next one (decision 0079).

use cucumber::{given, then};
use weft_ports::ObjectStore;

use crate::world::Weft;

/// A site whose build counts its builds in a file in its home, and serves the count.
#[given(regex = r"^the repository (\S+) counts its builds in its build's home$")]
fn counts_its_builds(world: &mut Weft, repo: String) {
    let build = r#"n=$(( $(cat "$HOME/builds" 2>/dev/null || echo 0) + 1 )); echo "$n" > "$HOME/builds"; mkdir -p public && echo "build $n" > public/index.html"#;
    let config = serde_json::json!({ "buildCommand": build, "outputDirectory": "public" }).to_string();
    world.repository = Some((repo, vec![("vercel.json".to_owned(), config)]));
}

/// The agent sends a build's cache on a thread of its own once the build is reported: wait, a while at most.
#[given(regex = r#"^the bucket "(.+)" comes to hold what (\S+)'s (production|preview) builds kept$"#)]
#[then(regex = r#"^the bucket "(.+)" comes to hold what (\S+)'s (production|preview) builds kept$"#)]
async fn comes_to_hold_the_cache(world: &mut Weft, _name: String, project: String, kind: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = state.projects().get(&weft_domain::TeamId::first(), &project).await.unwrap().id;
    let bucket = std::sync::Arc::clone(world.bucket.as_ref().expect("no bucket in this scenario"));
    let name = if kind == "production" { "production" } else { "previews" };
    let key = format!("cache/{id}/{name}.tar.gz");
    for _ in 0..500 {
        if bucket.list(&format!("cache/{id}/")).await.is_ok_and(|kept| kept.iter().any(|k| k.as_str() == key))
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("{project}'s {kind} cache never reached the bucket at {key}");
}
