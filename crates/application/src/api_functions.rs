//! A project's functions in `api/`, found in its checkout before it builds, as Vercel finds them with no configuration
//! (decision 0135): the Node ones run in Weft's function host, the app's web process, beside the files the project
//! serves, or, beside a server made for Vercel or the Node server of Next.js, Nuxt, Nitro, SvelteKit or Astro, in that
//! server's own process, which answers every other path (decisions 0136, 0137); a function in another language is named in a warning and answers 404, as the PRD leaves those
//! languages out of the first version; and once a project has any, `api/` is never served as files.

use weft_domain::api_functions::find;
use weft_domain::{API_HOST_COMMAND, ConfigKind, DeploySpec, Service, ServiceKind, ToolchainAsk};
use weft_ports::RepoFiles;

/// The frameworks whose own server answers `api/`, which Vercel's presets keep its functions from (`ignoreRuntimes`);
/// with Hydrogen 2, which Vercel finds as Remix (decision 0143).
const OWN_API: [&str; 7] = ["node", "bun", "remix", "hydrogen", "react-router", "redwoodjs", "storybook"];
/// The frameworks whose own Node server, started with its own command, has the functions loaded into it before it
/// starts (decision 0137), as Vercel runs them beside it.
const PRELOADED: [&str; 5] = ["nextjs", "nuxtjs", "nitro", "sveltekit", "astro"];
/// The most files under `api/` a build reads, so a folder of data cannot hold the agent up.
pub(crate) const MOST_FILES: usize = 10_000;

/// Finds the functions in `files`' `api/` folder and makes `spec` run them, or says why the deploy fails: two that
/// would answer the same path (in Vercel's words), or more files there than a build reads. Nothing changes for an
/// app built from its own Dockerfile or Procfile, a build output the repository holds, or a framework that serves
/// `api/` itself. Then whether the app runs on Bun is settled: its functions do, where it asks (decision 0159).
pub(crate) fn find_api(files: &dyn RepoFiles, spec: &mut DeploySpec) -> Result<(), String> {
    let found = place(files, spec);
    spec.settle_bun();
    found
}

/// Where the functions in `api/` run: in Weft's function host, beside the app's own server, or nowhere.
fn place(files: &dyn RepoFiles, spec: &mut DeploySpec) -> Result<(), String> {
    let own = matches!(spec.source, ConfigKind::Procfile | ConfigKind::Dockerfile | ConfigKind::BuildOutput);
    let framework = spec.build.framework.as_deref().unwrap_or_default();
    if own
        || spec.api_functions().is_some()
        || spec.build.dockerfile.is_some()
        || OWN_API.contains(&framework)
    {
        return Ok(());
    }
    let paths = walk(files)?;
    let Some(found) = find(&paths).map_err(|conflict| conflict.to_string())? else { return Ok(()) };
    let file = spec.source.file();
    // A server made for Vercel runs them in its own process (decision 0136), and so does a framework's own Node server,
    // which has them loaded before it starts (decision 0137); any other server answers everything.
    let preloaded = PRELOADED.contains(&framework);
    let nextjs = framework == "nextjs";
    let beside = spec.hosted_server() || (spec.web().is_some() && preloaded);
    if spec.web().is_some() && !beside {
        if !found.api.functions.is_empty() {
            let note = "not run: Weft runs the functions in api/ with no server, beside a server made for Vercel \
                        (an Express, Hono, Fastify, Koa, H3, Elysia or NestJS app it hosts), or beside the server of \
                        Next.js, Nuxt, Nitro, SvelteKit or Astro, and this app's own server answers every request";
            spec.warn("api/", "(whole folder)", note);
        }
        return Ok(());
    }
    for (function, runtime) in &found.unrun {
        let note = format!(
            "a {} function, which Weft does not run: it runs the Node functions in api/, and an app in any language \
             from its Dockerfile; this path answers 404",
            runtime.name()
        );
        spec.warn(function, "(whole file)", &note);
    }
    let mut api = found.api;
    for pattern in api.apply_function_rules(&spec.functions) {
        let note = if beside {
            "names none of the functions in api/; the server runs as a process, with no time limit per request"
        } else {
            "names none of the functions in api/"
        };
        spec.warn(file, &format!("functions.{pattern}"), note);
    }
    if beside {
        // Next.js answers the rest of `/api` with its own API routes, where Vercel leaves them to it; every other
        // framework's are answered 404 there, as on Vercel.
        api.rest_to_app = nextjs;
        spec.api_in_server = Some(api);
        return Ok(());
    }
    if !api.functions.is_empty() {
        spec.services.push(Service {
            name: "web".to_owned(),
            command: API_HOST_COMMAND.to_owned(),
            kind: ServiceKind::Web,
        });
        // The function host runs on Node, which a project with no package.json asks nothing of: the newest LTS release;
        // or on Bun beside it, where the project asks (`settle_bun`).
        spec.build.toolchain_ask.get_or_insert_with(ToolchainAsk::default);
    }
    spec.api = Some(api);
    Ok(())
}

/// Every file under `api/`, as `api/...`, leaving out `node_modules`: what Vercel weighs its functions' paths against.
fn walk(files: &dyn RepoFiles) -> Result<Vec<String>, String> {
    let (mut found, mut folders) = (Vec::new(), vec!["api".to_owned()]);
    while let Some(folder) = folders.pop() {
        for name in files.list(&folder).into_iter().filter(|name| name != "node_modules") {
            let path = format!("{folder}/{name}");
            if files.list(&path).is_empty() {
                found.push(path);
            } else {
                folders.push(path);
            }
            if found.len() + folders.len() > MOST_FILES {
                return Err(format!(
                    "api/ holds more than {MOST_FILES} files, more than a build reads there"
                ));
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
#[path = "api_functions_tests.rs"]
mod tests;
