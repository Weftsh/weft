//! Node servers in Vercel's zero-config shape (decision 0133): a repository made for Vercel's backends has no start
//! script, since Vercel never runs one, but an entry (`index.ts`, `src/app.js`) that imports its framework, or a plain
//! `server.js`. Each is found as Vercel's presets find it, in the same files and order, and runs through Weft's host,
//! which serves the app the entry exports, or lets the server it starts listen, on `PORT`.

use weft_ports::RepoFiles;

use crate::package::Package;

/// Where the agent writes the host beside the build, which starts each such server.
pub use weft_domain::SERVER_HOST;
/// The host itself.
pub const SERVER_HOST_SCRIPT: &str = include_str!("server-host.mjs");
/// Where the agent writes, beside each host that loads a project's own TypeScript, how it is loaded.
pub const TYPESCRIPT_HOOKS: &str = ".weft/typescript-hooks.mjs";
/// The hooks themselves, which the server host and the function host import.
pub const TYPESCRIPT_HOOKS_SCRIPT: &str = include_str!("typescript-hooks.mjs");
/// Where the agent writes, beside the server host and the preload, how the functions in `api/` are put beside a
/// server in its own process (decisions 0136, 0137), which both import.
pub const BESIDE: &str = ".weft/beside.mjs";
/// That module itself.
pub const BESIDE_SCRIPT: &str = include_str!("beside.mjs");
/// Where the agent writes, beside every host, how each answers for a function through Node's response, which they import.
pub const ANSWERING: &str = ".weft/answering.mjs";
/// That module itself.
pub const ANSWERING_SCRIPT: &str = include_str!("answering.mjs");
/// Where the agent writes what loads the functions in `api/` into a framework's own server before it starts (decision
/// 0137), which its web process is given through `NODE_OPTIONS` and `BUN_OPTIONS`.
pub use weft_domain::FUNCTIONS_PRELOAD;
/// The preload itself.
pub const FUNCTIONS_PRELOAD_SCRIPT: &str = include_str!("preload.mjs");

/// The frameworks Vercel runs from an entry, most specific first: NestJS runs on Express or Fastify, and supersedes
/// both, as it does on Vercel; the rest in the order of Vercel's own list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Backend {
    NestJs,
    Hono,
    Express,
    H3,
    Koa,
    Elysia,
    Fastify,
}

/// The extensions an entry may have, in the order Vercel's presets try them.
const EXTENSIONS: [&str; 6] = ["cjs", "js", "mjs", "mts", "ts", "cts"];
/// Where an entry may be, in order, for every framework but NestJS.
const ENTRIES: [&str; 6] = ["app", "index", "server", "src/index", "src/app", "src/server"];
/// Where a NestJS entry may be, in order: its own `main` first.
const NEST_ENTRIES: [&str; 8] =
    ["src/main", "main", "app", "index", "server", "src/app", "src/index", "src/server"];
/// Where a plain Node server may be, as Vercel's `node` preset finds it, whatever it imports.
const SERVERS: [&str; 2] = ["server", "src/server"];

impl Backend {
    const ALL: [Self; 7] =
        [Self::NestJs, Self::Hono, Self::Express, Self::H3, Self::Koa, Self::Elysia, Self::Fastify];

    /// The id `vercel.json`'s `framework` key uses.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::NestJs => "nestjs",
            Self::Hono => "hono",
            Self::Express => "express",
            Self::H3 => "h3",
            Self::Koa => "koa",
            Self::Elysia => "elysia",
            Self::Fastify => "fastify",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|backend| backend.id() == id)
    }

    /// The package its entry imports, and the repository depends on.
    const fn package(self) -> &'static str {
        match self {
            Self::NestJs => "@nestjs/core",
            other => other.id(),
        }
    }

    /// The first framework the repository depends on whose entry is there.
    pub(crate) fn detect(package: &Package, files: &dyn RepoFiles) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|backend| package.depends_on(backend.package()) && backend.entry(files).is_some())
    }

    /// Its entry: the first of the files Vercel looks in that imports it.
    pub(crate) fn entry(self, files: &dyn RepoFiles) -> Option<String> {
        let stems: &[&str] = if self == Self::NestJs { &NEST_ENTRIES } else { &ENTRIES };
        candidates(stems).find(|path| {
            files
                .read(path)
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .is_some_and(|text| imports(&text, self.package()))
        })
    }
}

/// A plain Node server's entry, as Vercel's `node` preset finds it: `server.js` or `src/server.ts`, whatever it imports.
pub(crate) fn server_entry(files: &dyn RepoFiles) -> Option<String> {
    candidates(&SERVERS).find(|path| files.exists(path))
}

/// The command that starts the server at `entry` through the host.
pub(crate) fn command(entry: &str) -> String {
    format!("node {SERVER_HOST} {entry}")
}

/// The command that serves an Oxygen worker's build (Hydrogen 2) from `entry` through Weft's host, which then gives it
/// the `caches` Vercel's builder leaves it: none, so its storefront asks Shopify each time.
pub(crate) fn worker_command(entry: &str) -> String {
    format!("node {SERVER_HOST} {entry} --oxygen")
}

fn candidates<'a>(stems: &'a [&'a str]) -> impl Iterator<Item = String> + 'a {
    stems.iter().flat_map(|stem| EXTENSIONS.iter().map(move |extension| format!("{stem}.{extension}")))
}

/// Whether `text` imports `package` itself, as Vercel's presets match it: `from "express"`, `require('express')`,
/// `import("express")` or `import 'express'`, never `express/lib` or a name that merely ends in it.
fn imports(text: &str, package: &str) -> bool {
    ['"', '\''].iter().any(|quote| {
        let quoted = format!("{quote}{package}");
        text.match_indices(&quoted).any(|(at, _)| {
            let closed = text.get(at + quoted.len()..).is_some_and(|after| after.starts_with(['"', '\'']));
            let before = text.get(..at).unwrap_or_default().trim_end();
            let before = before.strip_suffix('(').map_or(before, str::trim_end);
            let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
            let keyword = ["from", "require", "import"]
                .iter()
                .any(|keyword| before.strip_suffix(keyword).is_some_and(|rest| !rest.ends_with(word)));
            closed && keyword
        })
    })
}

#[cfg(test)]
#[path = "backend_tests.rs"]
mod tests;
