//! The frameworks Weft has presets for: how each is recognised, built and served, as Vercel's presets do.

use weft_domain::{BuildSystem, NITRO_SERVER, OutputWithin, SiteProgram};
use weft_ports::RepoFiles;

use crate::backend::{self, Backend};
use crate::manager::Manager;
use crate::package::Package;
use crate::statics::{self, StaticSite};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Framework {
    NextJs,
    Nuxt,
    Remix,
    /// Shopify's Hydrogen 2, Remix built as an Oxygen worker (`@shopify/remix-oxygen`): a `fetch(request, env, context)`
    /// handler and its client files, which Vercel's Remix builder runs as an edge function.
    Hydrogen,
    ReactRouter,
    SvelteKit,
    Astro,
    /// A site its build turns into files, by one of Vercel's presets for them (Gatsby, Create React App, Docusaurus,
    /// Angular, Storybook and the rest).
    Static(&'static StaticSite),
    Vite,
    /// A server on Nitro (`nitropack`, or `nitro` from its third release), built for Node as Nitro builds it when no
    /// host is named.
    Nitro,
    /// A Node or Bun HTTP server: its `start` script, or else its `server.js`, as Vercel's `node` preset runs it.
    Node,
    /// A server on a framework Vercel runs from the entry that imports it, with no start script (decision 0133).
    Backend(Backend),
    /// No framework: the build script, if any, and the files.
    Other,
}

/// How a build is served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Serve {
    /// Files from this directory of the build.
    Files(String),
    /// An app started with this command.
    App(String),
    /// A server started through Weft's host from this entry, with the files in `public` served before it, as
    /// Vercel's backends serve them (decision 0133).
    Server(String),
    /// An Oxygen worker's build (Hydrogen 2): its `fetch` handler served through Weft's host, with no cache, as Vercel
    /// serves it, and its client files in `dist/client` served before it.
    Worker(String),
    /// The checkout as it is.
    Checkout,
}

/// Something detection found that will not work on Weft, with what to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Problem {
    pub(crate) file: &'static str,
    pub(crate) key: &'static str,
    pub(crate) message: &'static str,
}

/// What it takes to build and serve one framework.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The framework's own build command, for a `package.json` with no `build` script.
    pub(crate) build: Option<String>,
    pub(crate) serve: Serve,
    pub(crate) problems: Vec<Problem>,
    /// Its build is not told it is on Vercel (decision 0138): Nitro's and Nuxt's tools read `VERCEL` or `VERCEL_ENV`,
    /// through std-env, as a reason to build for Vercel's platform rather than the Node server Weft runs.
    pub(crate) off_vercel: bool,
    /// Its build command runs even where `package.json` has a `build` script (Storybook's).
    pub(crate) build_always: bool,
    /// Where in its output directory its files are, when only its build can say (decision 0145).
    pub(crate) within: Option<OutputWithin>,
    /// What Vercel routes for it where it serves files (decision 0146).
    pub(crate) routes: Option<&'static crate::routes::Routes>,
    /// The program its build runs, fetched as Node is (decision 0157).
    pub(crate) program: Option<SiteProgram>,
    /// The system its build runs on in place of the server's (decision 0158).
    pub(crate) system: Option<BuildSystem>,
}

impl Plan {
    const fn new(build: Option<String>, serve: Serve, problems: Vec<Problem>) -> Self {
        Self {
            build,
            serve,
            problems,
            off_vercel: false,
            build_always: false,
            within: None,
            routes: None,
            program: None,
            system: None,
        }
    }
}

impl Framework {
    /// The id `vercel.json`'s `framework` key uses.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::NextJs => "nextjs",
            Self::Nuxt => "nuxtjs",
            Self::Remix => "remix",
            Self::Hydrogen => "hydrogen",
            Self::ReactRouter => "react-router",
            Self::SvelteKit => "sveltekit",
            Self::Astro => "astro",
            Self::Static(site) => site.id,
            Self::Vite => "vite",
            Self::Nitro => "nitro",
            Self::Node => "node",
            Self::Backend(backend) => backend.id(),
            Self::Other => "other",
        }
    }

    /// The framework `vercel.json` names, by Vercel's ids (`sveltekit-1` is SvelteKit's).
    pub(crate) fn from_id(id: &str) -> Option<Self> {
        const ALL: [Framework; 11] = [
            Framework::NextJs,
            Framework::Nuxt,
            Framework::Remix,
            Framework::Hydrogen,
            Framework::ReactRouter,
            Framework::SvelteKit,
            Framework::Astro,
            Framework::Vite,
            Framework::Nitro,
            Framework::Node,
            Framework::Other,
        ];
        if id == "sveltekit-1" {
            return Some(Self::SvelteKit);
        }
        ALL.into_iter()
            .find(|framework| framework.id() == id)
            .or_else(|| statics::named(id).map(Self::Static))
            .or_else(|| Backend::from_id(id).map(Self::Backend))
    }

    /// What `package.json` says, most specific first, in the order Vercel tries its presets: Remix and React Router run
    /// on Vite, Nitro supersedes it, and an app with a framework often has a `start` script too. A start script says
    /// how a server starts; one with none, made for Vercel, starts from the entry that imports its framework, or its
    /// `server.js`.
    pub(crate) fn detect(package: &Package, files: &dyn RepoFiles) -> Self {
        let by_dependency = [
            ("next", Self::NextJs),
            ("nuxt", Self::Nuxt),
            // Hydrogen 2 is Remix built for Shopify's Oxygen, so it comes before Remix, which its apps depend on too.
            ("@shopify/remix-oxygen", Self::Hydrogen),
            ("@remix-run/dev", Self::Remix),
            ("@react-router/dev", Self::ReactRouter),
            ("@sveltejs/kit", Self::SvelteKit),
            ("astro", Self::Astro),
        ];
        if let Some((_, framework)) = by_dependency.iter().find(|(name, _)| package.depends_on(name)) {
            return *framework;
        }
        let site = |sites| statics::detect(sites, package, files).map(Self::Static);
        if let Some(found) = site(statics::BEFORE_CRA).or_else(|| site(statics::BEFORE_VITE)) {
            return found;
        }
        // Nitro comes after every framework built on it (Nuxt) and supersedes Vite on Vercel.
        let nitro = package.depends_on("nitropack") || package.depends_on("nitro");
        if package.depends_on_any("@sveltejs/adapter-") {
            Self::SvelteKit
        } else if package.depends_on("vite") && !nitro {
            Self::Vite
        } else if let Some(found) = site(statics::AFTER_VITE) {
            found
        } else if nitro {
            Self::Nitro
        } else if package.has_script("start") {
            Self::Node
        } else if let Some(backend) = Backend::detect(package, files) {
            Self::Backend(backend)
        } else if backend::server_entry(files).is_some() {
            Self::Node
        } else {
            Self::Other
        }
    }

    /// How to build and serve this framework in this repository.
    pub(crate) fn plan(self, package: &Package, manager: Manager, files: &dyn RepoFiles) -> Plan {
        let start = |fallback: &str| {
            Serve::App(if package.has_script("start") {
                manager.run("start")
            } else {
                manager.exec(fallback)
            })
        };
        let files_in = |dir: &str| Serve::Files(dir.to_owned());
        let mut problems = Vec::new();
        let (build, serve) = match self {
            Self::NextJs => {
                let exported = config_says(files, "next.config", &["output: 'export'", "output: \"export\""]);
                // `next start`, never the app's own start script, which Vercel never runs: one that names its own
                // port (`next start -p 3001`, as a microfrontend's does) would not listen on the one Weft gives it.
                (
                    "next build",
                    if exported { files_in("out") } else { Serve::App(manager.exec("next start")) },
                )
            }
            Self::Nuxt => ("nuxt build", Serve::App(format!("node {NITRO_SERVER}"))),
            Self::Nitro => ("nitro build", Serve::App(format!("node {NITRO_SERVER}"))),
            Self::Remix => ("remix vite:build", start("remix-serve ./build/server/index.js")),
            // Its classic compiler builds the worker into `dist/worker`; on Vite, into `dist/server`.
            Self::Hydrogen => {
                let vite = ["ts", "js", "mjs"].iter().any(|ext| files.exists(&format!("vite.config.{ext}")));
                let entry = if vite { "dist/server/index.js" } else { "dist/worker/index.js" };
                ("shopify hydrogen build", Serve::Worker(entry.to_owned()))
            }
            Self::ReactRouter => {
                let spa = config_says(files, "react-router.config", &["ssr: false"]);
                let serve = if spa {
                    files_in("build/client")
                } else {
                    start("react-router-serve ./build/server/index.js")
                };
                ("react-router build", serve)
            }
            Self::SvelteKit => ("vite build", sveltekit(package, files, &mut problems)),
            Self::Astro => {
                let serve = if package.depends_on("@astrojs/vercel") {
                    build_output()
                } else if package.depends_on("@astrojs/node") {
                    Serve::App("node ./dist/server/entry.mjs".to_owned())
                } else {
                    files_in("dist")
                };
                ("astro build", serve)
            }
            // As Vercel writes it: the build finds the dependencies' programs on its `PATH`, and some run two
            // (`ng build && scully`) or run through `npx` already.
            Self::Static(site) => return static_plan(site, files, problems),
            Self::Vite => ("vite build", files_in("dist")),
            Self::Node => {
                let entry = backend::server_entry(files).filter(|_| !package.has_script("start"));
                let serve = entry.map_or_else(|| Serve::App(manager.run("start")), Serve::Server);
                return Plan::new(None, serve, problems);
            }
            Self::Backend(framework) => {
                let serve = match framework.entry(files) {
                    Some(entry) => Serve::Server(entry),
                    None if package.has_script("start") => Serve::App(manager.run("start")),
                    None => {
                        problems.push(Problem {
                            file: "package.json",
                            key: framework.id(),
                            message: "has no entry that imports it in app, index, server, src/index, src/app or \
                                      src/server (.js, .cjs, .mjs, .ts, .cts or .mts), and no start script: add one",
                        });
                        // As on Vercel, whose backends serve `public` beside the server; never the checkout, which is
                        // the server's source.
                        Serve::Files("public".to_owned())
                    }
                };
                return Plan::new(None, serve, problems);
            }
            Self::Other => {
                let serve = if files.exists("public") { files_in("public") } else { Serve::Checkout };
                return Plan::new(None, serve, problems);
            }
        };
        let off_vercel = matches!(self, Self::Nuxt | Self::Nitro);
        // Astro's routes count only where it builds files: a server or `.vercel/output` routes for itself.
        let routes = matches!(self, Self::Astro).then_some(&crate::routes::ASTRO);
        Plan { off_vercel, routes, ..Plan::new(Some(manager.exec(build)), serve, problems) }
    }
}

/// A static site's plan, as Vercel's preset for it says.
fn static_plan(site: &'static StaticSite, files: &dyn RepoFiles, problems: Vec<Problem>) -> Plan {
    let serve = Serve::Files(crate::programs::output(site, files));
    let (build_always, within, routes, program) = (site.build_always, site.within, site.routes, site.program);
    let build = Some(site.build.to_owned());
    let system = site.system;
    Plan { build_always, within, routes, program, system, ..Plan::new(build, serve, problems) }
}

/// What a Vercel adapter builds: `.vercel/output`, which the build reads once it has run (decision 0023)
/// and serves in place of this.
fn build_output() -> Serve {
    Serve::Files(".vercel/output/static".to_owned())
}

/// SvelteKit is served the way its adapter builds it: `adapter-node` as an app (`node build`),
/// `adapter-static` as files in `build`, `adapter-vercel` from `.vercel/output`, and `adapter-auto` from there too:
/// it builds with `adapter-vercel` where `VERCEL` is set, as it is in every build (decision 0138). Any other
/// adapter is named, with what to use instead.
fn sveltekit(package: &Package, files: &dyn RepoFiles, problems: &mut Vec<Problem>) -> Serve {
    let uses = |adapter: &str| {
        config_says(files, "svelte.config", &[adapter])
            || (!files.exists("svelte.config.js") && package.depends_on(adapter))
    };
    if uses("@sveltejs/adapter-static") {
        return Serve::Files("build".to_owned());
    }
    if uses("@sveltejs/adapter-vercel") || uses("@sveltejs/adapter-auto") {
        return build_output();
    }
    if !uses("@sveltejs/adapter-node") {
        problems.push(Problem {
            file: "svelte.config.js",
            key: "kit.adapter",
            message: "names an adapter Weft does not serve: use @sveltejs/adapter-node for an app, \
                      @sveltejs/adapter-vercel or @sveltejs/adapter-auto to deploy its build output, or \
                      @sveltejs/adapter-static for files",
        });
    }
    Serve::App("node build".to_owned())
}

/// Whether the framework's config file (`next.config.js`, `.mjs`, `.ts` or `.cjs`) contains any of
/// `needles`. Read as text: the file is code, and is never run to find out.
fn config_says(files: &dyn RepoFiles, stem: &str, needles: &[&str]) -> bool {
    ["js", "mjs", "ts", "cjs", "mts"].iter().any(|extension| {
        files
            .read(&format!("{stem}.{extension}"))
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .is_some_and(|text| needles.iter().any(|needle| text.contains(needle)))
    })
}
