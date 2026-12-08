//! `frameworks.feature`'s servers made for Vercel: repositories with no start script whose entry imports Express or
//! Hono, and a Hydrogen storefront's Oxygen worker, built and run by the real agent through Weft's server host on the
//! machine's `node`. Installing either would
//! need the network, so each is a package in the repository (a `file:` dependency, which npm installs offline)
//! standing in for it with what the host needs of it; the real frameworks are flow 109 in docs/e2e.md.

use cucumber::given;

use crate::world::Weft;

/// What the host needs of Express: an app that is a Node handler, with `get`, `use` and `listen`.
const EXPRESS: &str = r#"module.exports = function express() {
  const routes = new Map();
  const app = (req, res) => {
    const handler = routes.get(req.url);
    if (!handler) return res.writeHead(404).end("no route");
    req.path = req.url;
    res.send = (body) => res.end(body);
    handler(req, res);
  };
  app.get = (path, handler) => (routes.set(path, handler), app);
  app.use = () => app;
  app.listen = (...args) => require("http").createServer(app).listen(...args);
  return app;
};
"#;

/// What the host needs of Hono: an app whose `fetch` takes a web-standard request.
const HONO: &str = r#"export class Hono {
  routes = new Map();
  get(path, handler) {
    this.routes.set(path, handler);
    return this;
  }
  fetch = (request) => {
    const path = new URL(request.url).pathname;
    const handler = this.routes.get(path);
    if (!handler) return new Response("no route", { status: 404 });
    return handler({ req: { path }, text: (body) => new Response(body) });
  };
}
"#;

#[given(
    regex = r"^the repository (\S+), made for Vercel, runs (Express|Hono) from (\S+), which (exports its app|exports an app with a fetch|listens on port 3000 of its own)$"
)]
fn a_server_made_for_vercel(world: &mut Weft, repo: String, framework: String, entry: String, shape: String) {
    let package = framework.to_lowercase();
    let source = match shape.as_str() {
        "exports its app" => {
            "const express = require(\"express\");\nconst app = express();\n\
             app.get(\"/hi\", (req, res) => res.send(\"Hello from Express at \" + req.path));\nmodule.exports = app;\n"
        }
        "exports an app with a fetch" => {
            "import { Hono } from \"hono\";\nconst app = new Hono();\n\
             app.get(\"/hi\", (c) => c.text(\"Hello from Hono at \" + c.req.path));\nexport default app;\n"
        }
        // Vercel serves it whatever port it names, and so does Weft's host: on the one the agent chose.
        _ => {
            "const express = require(\"express\");\nconst app = express();\n\
             app.get(\"/hi\", (req, res) => res.send(\"Hello from Express at \" + req.path));\n\
             app.listen(3000, () => console.log(\"listening on 3000\"));\n"
        }
    };
    let (manifest, module, file) = match package.as_str() {
        "hono" => (
            r#"{ "name": "hono", "version": "4.9.0", "type": "module", "exports": "./index.js" }"#,
            HONO,
            "hono/index.js",
        ),
        _ => {
            (r#"{ "name": "express", "version": "5.1.0", "main": "index.js" }"#, EXPRESS, "express/index.js")
        }
    };
    let dependencies = serde_json::json!({ "name": "shop", "private": true,
        "dependencies": { package.clone(): format!("file:./{package}") } });
    let files = vec![
        ("package.json".to_owned(), dependencies.to_string()),
        (format!("{package}/package.json"), manifest.to_owned()),
        (file.to_owned(), module.to_owned()),
        (entry, source.to_owned()),
        ("public/logo.txt".to_owned(), "a file from public".to_owned()),
    ];
    world.repository = Some((repo, files));
}

/// The same Express app with no `public` in its checkout: its build writes the folder, which Vercel serves all the same.
#[given(
    regex = r"^the repository (\S+), made for Vercel, runs Express from (\S+), whose build writes its public folder$"
)]
fn a_server_whose_build_writes_public(world: &mut Weft, repo: String, entry: String) {
    a_server_made_for_vercel(world, repo, "Express".to_owned(), entry, "exports its app".to_owned());
    let Some((_, files)) = world.repository.as_mut() else { return };
    files.retain(|(path, _)| !path.starts_with("public/"));
    for (path, content) in files.iter_mut() {
        if path == "package.json" {
            let mut package: serde_json::Value =
                serde_json::from_str(content).expect("the step's own package.json");
            package["scripts"] = serde_json::json!({ "build": "node build.js" });
            *content = package.to_string();
        }
    }
    let build = "const fs = require(\"node:fs\");\nfs.mkdirSync(\"public\", { recursive: true });\n\
                 fs.writeFileSync(\"public/logo.txt\", \"a file the build wrote\");\n";
    files.push(("build.js".to_owned(), build.to_owned()));
}

/// What a Hydrogen 2 build leaves, as Shopify's classic compiler leaves it: an Oxygen worker, whose default export's
/// `fetch` takes the request, the environment (naming the store it reads from) and a context, and opens its cache with
/// `caches.open`; and the client's files. Its build writes both, as `shopify hydrogen build` would.
const HYDROGEN_BUILD: &str = r#"import fs from "node:fs";
fs.mkdirSync("dist/worker", { recursive: true });
fs.mkdirSync("dist/client/build", { recursive: true });
fs.writeFileSync("dist/client/build/entry.js", "client code");
fs.writeFileSync("dist/worker/index.js", `export default {
  async fetch(request, env, context) {
    const cache = await caches.open("hydrogen");
    context.waitUntil(Promise.resolve());
    const path = new URL(request.url).pathname;
    const store = env.PUBLIC_STORE_DOMAIN;
    return new Response("Storefront of " + store + " at " + path + " in " + env.VERCEL_ENV + ", with " + (cache === undefined ? "no cache" : "a cache"));
  },
};
`);
"#;

#[given(regex = r"^the repository (\S+) is a Hydrogen storefront whose worker opens a cache$")]
fn a_hydrogen_storefront(world: &mut Weft, repo: String) {
    // `@shopify/remix-oxygen` is what makes it Hydrogen; a package in the repository stands in for it, offline.
    let package = r#"{ "name": "shop", "private": true, "type": "module", "scripts": { "build": "node build.mjs" },
        "dependencies": { "@shopify/remix-oxygen": "file:./remix-oxygen" } }"#;
    let files = vec![
        ("package.json".to_owned(), package.to_owned()),
        (
            "remix-oxygen/package.json".to_owned(),
            r#"{ "name": "@shopify/remix-oxygen", "version": "1.0.4" }"#.to_owned(),
        ),
        ("build.mjs".to_owned(), HYDROGEN_BUILD.to_owned()),
    ];
    world.repository = Some((repo, files));
}
