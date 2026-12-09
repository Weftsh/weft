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

/// `gatsby build` for Gatsby 3, which Vercel's builder plugin leaves alone: it counts its builds in `.cache`, and
/// says in its page which build first wrote `public`, as installing Gatsby would need the network.
const GATSBY_COUNTING: &str = r#"#!/usr/bin/env node
const fs = require("fs");
const builds = Number(fs.existsSync(".cache/builds") ? fs.readFileSync(".cache/builds", "utf8") : 0) + 1;
fs.mkdirSync(".cache", { recursive: true });
fs.writeFileSync(".cache/builds", String(builds));
fs.mkdirSync("public", { recursive: true });
if (!fs.existsSync("public/first.txt")) fs.writeFileSync("public/first.txt", `build ${builds}`);
const first = fs.readFileSync("public/first.txt", "utf8");
fs.writeFileSync("public/index.html", `build ${builds}, its public folder kept from ${first}`);
"#;

/// A Gatsby site whose build counts its builds in `.cache` and says what `public` held, and, when it `commits`, a
/// `public` folder of its own.
#[given(
    regex = r"^the repository (\S+) is a Gatsby site that counts its builds in \.cache( and commits its public folder)?$"
)]
fn a_counting_gatsby_site(world: &mut Weft, repo: String, commits: String) {
    let package = r#"{ "name": "blog", "private": true,
  "scripts": { "build": "gatsby build" },
  "dependencies": { "gatsby": "file:./gatsby-3" } }"#;
    let mut files = vec![
        ("package.json".to_owned(), package.to_owned()),
        (
            "gatsby-3/package.json".to_owned(),
            r#"{ "name": "gatsby", "version": "3.15.0", "bin": { "gatsby": "cli.js" } }"#.to_owned(),
        ),
        ("gatsby-3/cli.js".to_owned(), GATSBY_COUNTING.to_owned()),
    ];
    if !commits.is_empty() {
        files.push(("public/first.txt".to_owned(), "the commit".to_owned()));
    }
    world.repository = Some((repo, files));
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
