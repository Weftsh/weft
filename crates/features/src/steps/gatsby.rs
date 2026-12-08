//! A Gatsby site, built as Vercel builds one (decision 0147). Installing Gatsby would need the network, so a package
//! in the repository stands in for it, as for Next.js: `gatsby build` leaves what Gatsby leaves (its `public` folder,
//! the engines in `.cache` that render a page on request, and the code it compiled for a Gatsby Function) and calls
//! gatsby-node's `onPostBuild` with a store holding the site's pages, redirects, Functions and config, as Gatsby does.
//! The real Gatsby is flow 126 in docs/e2e.md.

use cucumber::{given, then};

use crate::steps::builds::answer;
use crate::world::Weft;

/// `gatsby build`: the site's files and engines, then gatsby-node's `onPostBuild`. Its query engine reads the
/// datastore from where it is told and lets the copy go once read, as a stand-in has no database to keep open.
const GATSBY_STAND_IN: &str = r#"#!/usr/bin/env node
const fs = require("fs");
const path = require("path");
if (process.argv[2] !== "build") process.exit(1);
const write = (file, text) => {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
};
write("public/index.html", "<h1>Gatsby home</h1>");
write("public/about/index.html", "<h1>About</h1>");
write("public/404.html", "<h1>Gatsby's 404</h1>");
write(".cache/data/datastore/store.txt", "the datastore's copy");
write(
  ".cache/query-engine/index.js",
  "const fs = require('fs'), path = require('path');\n" +
    "exports.GraphQLEngine = class { constructor({ dbPath }) {\n" +
    "  this.store = fs.readFileSync(path.join(dbPath, 'store.txt'), 'utf8');\n" +
    "  fs.rmSync(dbPath, { recursive: true, force: true });\n} };\n",
);
write(
  ".cache/page-ssr/index.js",
  "exports.getData = async ({ pathName, graphqlEngine }) => ({ pathName, store: graphqlEngine.store,\n" +
    "  serverDataHeaders: { 'x-rendered-by': 'gatsby' } });\n" +
    "exports.renderHTML = async ({ data }) => 'Rendered ' + data.pathName + ' from ' + data.store;\n" +
    "exports.renderPageData = async ({ data }) => ({ path: data.pathName });\n",
);
write(".cache/functions/hello.js", "exports.default = (req, res) => res.send('Hello from a Gatsby Function');\n");
const node = require(path.resolve("gatsby-node.js"));
const state = {
  pages: new Map([
    ["/", { path: "/", mode: "SSG" }],
    ["/ssr/", { path: "/ssr/", mode: "SSR" }],
  ]),
  redirects: [{ fromPath: "/old/", toPath: "/new/", isPermanent: true }],
  functions: [{ functionRoute: "hello", relativeCompiledFilePath: "hello.js", originalRelativeFilePath: "hello.js" }],
  config: { pathPrefix: "", trailingSlash: "always" },
};
Promise.resolve(node.onPostBuild?.({ store: { getState: () => state } })).catch((error) => {
  console.error(error);
  process.exit(1);
});
"#;

#[given(
    regex = r"^the repository (\S+) is a Gatsby site with its own onPostBuild, a page rendered on request, a Function and a redirect$"
)]
fn a_gatsby_site(world: &mut Weft, repo: String) {
    // Vercel reads Gatsby's version from the range package.json gives it, as Weft does: the stand-in's folder names
    // its major version, so `file:./gatsby-5` reads as Gatsby 5.
    let package = r#"{ "name": "shop", "private": true,
  "scripts": { "build": "gatsby build" },
  "dependencies": { "gatsby": "file:./gatsby-5" } }"#;
    // The site's own onPostBuild, which runs before Weft's: what it adds to `public` is served.
    let own = "exports.onPostBuild = () => require('fs').writeFileSync('public/own.txt', 'the site\\'s own onPostBuild');\n";
    let files = vec![
        ("package.json".to_owned(), package.to_owned()),
        ("gatsby-node.js".to_owned(), own.to_owned()),
        (
            "gatsby-5/package.json".to_owned(),
            r#"{ "name": "gatsby", "version": "5.13.0", "bin": { "gatsby": "cli.js" } }"#.to_owned(),
        ),
        ("gatsby-5/cli.js".to_owned(), GATSBY_STAND_IN.to_owned()),
    ];
    world.repository = Some((repo, files));
}

#[then(expr = "the router on that server redirects {string} to {string} with status {int}")]
async fn the_router_redirects_with(world: &mut Weft, url: String, location: String, status: u16) {
    let (got, headers, _) = answer(world, &url, &[]).await;
    assert_eq!(got, status, "{url}");
    assert_eq!(headers.get("location").and_then(|v| v.to_str().ok()), Some(location.as_str()), "{url}");
}

#[then(expr = "the router on that server answers {string} with the page data of {string} and its ETag")]
async fn the_router_answers_page_data(world: &mut Weft, url: String, page: String) {
    let (status, headers, body) = answer(world, &url, &[]).await;
    assert_eq!(status, 200, "{url}: {body}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap(),
        serde_json::json!({ "path": page })
    );
    // The `etag` package's strong ETag, as Vercel's handler sends: the body's length in hex, then its SHA-1.
    let etag = headers.get("etag").and_then(|v| v.to_str().ok()).unwrap_or_default();
    let length = format!("\"{:x}-", body.len());
    assert!(etag.starts_with(&length) && etag.len() == length.len() + 27 + 1, "{etag}");
}
