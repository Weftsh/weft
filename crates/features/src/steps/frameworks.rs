//! `frameworks.feature`: framework detection, read through the real detector, and repositories with no
//! deploy config built by the real agent. These run `npm` and `node`, which every machine the gates run on
//! has (the marketing site's gate needs them too).

use cucumber::gherkin::Step;
use cucumber::{given, then};
use weft_domain::ConfigKind;

use crate::world::Weft;

fn docstring(step: &Step) -> String {
    step.docstring.clone().expect("this step needs a \"\"\" block").trim().to_owned()
}

#[given(regex = r"^(?:a repository whose|its) package\.json is$")]
fn its_package_json_is(world: &mut Weft, step: &Step) {
    world.files.push(("package.json".to_owned(), docstring(step)));
}

#[given(expr = "its folder {string} holds the package.json")]
fn its_folder_holds_a_package_json(world: &mut Weft, folder: String, step: &Step) {
    world.files.push((format!("{folder}/package.json"), docstring(step)));
}

#[given("a repository whose Procfile is")]
fn a_repository_whose_procfile_is(world: &mut Weft, step: &Step) {
    world.files.push(("Procfile".to_owned(), docstring(step)));
}

#[given(expr = "it has the file {string}")]
fn it_has_the_file(world: &mut Weft, path: String) {
    world.files.push((path, String::new()));
}

#[given(expr = "it has the file {string} importing {string}")]
fn it_has_the_file_importing(world: &mut Weft, path: String, package: String) {
    world.files.push((path, format!("import app from '{package}';\nexport default app;\n")));
}

#[then("the configuration comes from framework detection")]
fn it_comes_from_detection(world: &mut Weft) {
    assert_eq!(world.spec().source, ConfigKind::Detected);
}

#[then(regex = r"^it asks for (pnpm|yarn|bun) (\S+)$")]
fn it_asks_for_the_manager(world: &mut Weft, tool: String, version: String) {
    let ask = world.spec().build.toolchain_ask.as_ref().and_then(|ask| ask.manager.as_ref());
    let said = ask
        .map(|ask| (format!("{:?}", ask.tool).to_lowercase(), ask.version.as_ref().map(ToString::to_string)));
    assert_eq!(said, Some((tool, Some(version))), "{ask:?}");
}

#[then("it runs on Bun, fetched beside its package manager")]
fn it_runs_on_bun(world: &mut Weft) {
    let build = &world.spec().build;
    assert_eq!(build.bun, Some(weft_domain::BUN_MAJOR));
    let bun = build.toolchain_ask.as_ref().and_then(|ask| ask.bun.as_ref());
    assert_eq!(bun, Some(&weft_domain::ManagerAsk::latest(weft_domain::ManagerTool::Bun)), "{build:?}");
}

#[then("the configuration comes from the Procfile")]
fn it_comes_from_the_procfile(world: &mut Weft) {
    assert_eq!(world.spec().source, ConfigKind::Procfile);
}

#[then(expr = "the framework is {string}")]
fn the_framework_is(world: &mut Weft, framework: String) {
    assert_eq!(world.spec().build.framework.as_deref(), Some(framework.as_str()));
}

#[then(expr = "the install command is {string}")]
fn the_install_command_is(world: &mut Weft, command: String) {
    assert_eq!(world.spec().build.install_command.as_deref(), Some(command.as_str()));
}

#[then(expr = "the app starts with {string}")]
fn the_app_starts_with(world: &mut Weft, command: String) {
    assert_eq!(world.spec().web().map(|s| s.command.as_str()), Some(command.as_str()), "{:?}", world.spec());
    assert_eq!(world.spec().build.output_directory, None);
}

#[then(expr = "the files in {string} are served before the app, which starts with {string}")]
fn the_files_are_served_before_the_app(world: &mut Weft, directory: String, command: String) {
    assert_eq!(world.spec().build.output_directory.as_deref(), Some(directory.as_str()));
    assert_eq!(world.spec().web().map(|s| s.command.as_str()), Some(command.as_str()));
}

#[then(expr = "the files are served from {string}")]
fn the_files_are_served_from(world: &mut Weft, directory: String) {
    assert_eq!(world.spec().build.output_directory.as_deref(), Some(directory.as_str()));
    assert_eq!(world.spec().web(), None);
}

/// A Node HTTP server on `$PORT` that answers every GET with `<greeting> at <path>`.
fn node_server(greeting: &str) -> String {
    format!(
        r#"require("http")
  .createServer((req, res) => res.end("{greeting} at " + req.url))
  .listen(Number(process.env.PORT), "127.0.0.1");
"#
    )
}

#[given(regex = r#"^the repository (\S+) is a Node server with no deploy config that answers "([^"]+)"$"#)]
fn a_node_server(world: &mut Weft, repo: String, greeting: String) {
    let package = r#"{ "name": "shop", "private": true, "scripts": { "start": "node server.js" } }"#;
    let files = vec![
        ("package.json".to_owned(), package.to_owned()),
        ("server.js".to_owned(), node_server(&greeting)),
    ];
    world.repository = Some((repo, files));
}

/// What Weft needs of Next.js, and no more: `next build` leaves `.next`, and `next start` serves it on `$PORT`.
const NEXT_STAND_IN: &str = r#"#!/usr/bin/env node
const fs = require("fs");
const command = process.argv[2];
if (command === "build") {
  fs.mkdirSync(".next", { recursive: true });
  fs.writeFileSync(".next/BUILD_ID", "b1");
} else if (command === "start") {
  const id = fs.readFileSync(".next/BUILD_ID", "utf8");
  require("http")
    .createServer((req, res) => res.end("Next.js build " + id + " at " + req.url))
    .listen(Number(process.env.PORT), "127.0.0.1");
} else {
  process.exit(1);
}
"#;

#[given(regex = r"^the repository (\S+) is a Next\.js app with no deploy config$")]
fn a_nextjs_app(world: &mut Weft, repo: String) {
    // Installing Next.js would need the network, so `next` is a package in the repository (a `file:` dependency,
    // which npm installs offline) standing in for it. The real Next.js is flow 62 in docs/e2e.md (decision 0075).
    let package = r#"{ "name": "shop", "private": true,
  "scripts": { "build": "next build", "start": "next start" },
  "dependencies": { "next": "file:./next" } }"#;
    let files = vec![
        ("package.json".to_owned(), package.to_owned()),
        (
            "next/package.json".to_owned(),
            r#"{ "name": "next", "version": "15.5.0", "bin": { "next": "next.js" } }"#.to_owned(),
        ),
        ("next/next.js".to_owned(), NEXT_STAND_IN.to_owned()),
    ];
    world.repository = Some((repo, files));
}

/// What Weft needs of Nitro, and no more: `nitro build` leaves the server it builds for Node, which serves on `$PORT`.
/// Nitro's `build`, choosing its preset as Nitro does (`NITRO_PRESET`, then `SERVER_PRESET`, then the host it finds:
/// Vercel's output wherever `VERCEL` or `VERCEL_ENV` is set), and its server saying which preset it was built with,
/// for which of Vercel's environments, and whether in CI.
const NITRO_STAND_IN: &str = r#"#!/usr/bin/env node
const fs = require("fs");
if (process.argv[2] !== "build") process.exit(1);
const env = process.env;
const preset = env.NITRO_PRESET || env.SERVER_PRESET || (env.VERCEL || env.VERCEL_ENV ? "vercel" : "node-server");
if (preset === "vercel") {
  fs.mkdirSync(".vercel/output/static", { recursive: true });
  fs.writeFileSync(".vercel/output/config.json", JSON.stringify({ version: 3 }));
  fs.writeFileSync(".vercel/output/static/index.html", "Nitro's output for Vercel");
  process.exit(0);
}
const built = JSON.stringify(preset + ", built for " + env.VERCEL_TARGET_ENV + (env.CI ? " in CI" : ""));
fs.mkdirSync(".output/server", { recursive: true });
fs.writeFileSync(
  ".output/server/index.mjs",
  "import http from 'node:http';\n" +
    "http.createServer((req, res) => res.end(req.url === '/built' ? " + built + " : 'Nitro at ' + req.url))" +
    ".listen(Number(process.env.PORT), '127.0.0.1');\n",
);
"#;

#[given(regex = r"^the repository (\S+) is a Nitro app with no deploy config$")]
fn a_nitro_app(world: &mut Weft, repo: String) {
    // As with Next.js, a package in the repository stands in for Nitro, which would need the network to install.
    let package = r#"{ "name": "shop", "private": true,
  "scripts": { "build": "nitro build" },
  "dependencies": { "nitropack": "file:./nitropack" } }"#;
    let files = vec![
        ("package.json".to_owned(), package.to_owned()),
        (
            "nitropack/package.json".to_owned(),
            r#"{ "name": "nitropack", "version": "2.14.0", "bin": { "nitro": "nitro.js" } }"#.to_owned(),
        ),
        ("nitropack/nitro.js".to_owned(), NITRO_STAND_IN.to_owned()),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r"^the repository (\S+) is an Astro site whose vercel\.json sets only its install command$")]
fn an_astro_site(world: &mut Weft, repo: String) {
    // Installing Astro would need the network, so the install is a no-op and the build script stands in for
    // `astro build`: what is under test is that the preset runs the script and serves `dist`.
    let build = "mkdir -p dist && echo '<h1>Built by the Astro preset</h1>' > dist/index.html";
    let package = serde_json::json!({
        "name": "shop",
        "private": true,
        "scripts": { "build": build },
        "devDependencies": { "astro": "5.0.0" }
    });
    let files = vec![
        ("vercel.json".to_owned(), r#"{ "installCommand": "true" }"#.to_owned()),
        ("package.json".to_owned(), package.to_string()),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r#"^the repository (\S+) is an Angular app whose build leaves its site in "([^"]+)"$"#)]
fn an_angular_app(world: &mut Weft, repo: String, site: String) {
    // As for Astro: the build script stands in for `ng build`, which leaves the server beside the site it builds.
    let server =
        site.rsplit_once('/').map_or("server".to_owned(), |(project, _)| format!("{project}/server"));
    let build = format!(
        "mkdir -p {site} {server} && echo \"<h1>Angular's browser build</h1>\" > {site}/index.html && \
         echo 'export {{}}' > {server}/server.mjs"
    );
    let package = serde_json::json!({
        "name": "shop", "private": true,
        "scripts": { "build": build },
        "devDependencies": { "@angular/cli": "19.0.0" }
    });
    let files = vec![
        ("vercel.json".to_owned(), r#"{ "installCommand": "true" }"#.to_owned()),
        ("package.json".to_owned(), package.to_string()),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r"^the repository (\S+) is a Storybook whose build script builds something else$")]
fn a_storybook(world: &mut Weft, repo: String) {
    // A package in the repository stands in for Storybook, as for Nitro: `storybook build` writes its site.
    let program = "#!/usr/bin/env node\nconst fs = require('node:fs');\n\
                   fs.mkdirSync('storybook-static', { recursive: true });\n\
                   fs.writeFileSync('storybook-static/index.html', '<h1>Storybook</h1>');\n";
    let package = r#"{ "name": "shop", "private": true,
  "scripts": { "build": "echo 'the app, not its stories' && exit 1" },
  "devDependencies": { "storybook": "file:./storybook" } }"#;
    let files = vec![
        ("package.json".to_owned(), package.to_owned()),
        (
            "storybook/package.json".to_owned(),
            r#"{ "name": "storybook", "version": "8.6.0", "bin": { "storybook": "storybook.js" } }"#
                .to_owned(),
        ),
        ("storybook/storybook.js".to_owned(), program.to_owned()),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r"^the repository (\S+) is a Create React App whose build leaves its page and one script$")]
fn a_create_react_app(world: &mut Weft, repo: String) {
    // As for Astro: the build script stands in for `react-scripts build`.
    let build = "mkdir -p build/static/js && echo '<h1>React app</h1>' > build/index.html && \
                 echo 'console.log(1)' > build/static/js/main.js";
    let package = serde_json::json!({
        "name": "shop", "private": true,
        "scripts": { "build": build },
        "devDependencies": { "react-scripts": "5.0.1" }
    });
    let files = vec![
        ("vercel.json".to_owned(), r#"{ "installCommand": "true" }"#.to_owned()),
        ("package.json".to_owned(), package.to_string()),
    ];
    world.repository = Some((repo, files));
}

#[then(expr = "the router's answer to {string} has {string} set to {string}")]
async fn the_answer_has_header(world: &mut Weft, url: String, name: String, value: String) {
    let (_, headers, _) = crate::steps::builds::answer(world, &url, &[]).await;
    assert_eq!(headers.get(name.as_str()).and_then(|v| v.to_str().ok()), Some(value.as_str()), "{url}");
}
