//! Vercel's presets for sites a build turns into files (`@vercel/frameworks`): what says a repository uses one, the
//! command that builds it when `package.json` has no `build` script, and the folder it builds into. Detection tries
//! them in Vercel's order, in three runs around the presets Weft decides by more than a dependency: before
//! Create React App, before Vite, and after Vite.

use weft_domain::{BuildSystem, OutputWithin, SiteProgram};
use weft_ports::RepoFiles;

use crate::package::Package;
use crate::routes::{self, Routes};

/// What says a repository uses a preset.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Detector {
    /// A dependency or dev dependency of this name.
    Package(&'static str),
    /// A dependency of this name whose version is in this major line, as Vercel reads it (`^2.1.0`, `2.x`).
    Major(&'static str, &'static str),
    /// A file or folder at this path in the project.
    Path(&'static str),
    /// A file at this path that holds this text (Vercel's `matchContent`, which these never need as a pattern).
    Content(&'static str, &'static str),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct StaticSite {
    /// The id `vercel.json`'s `framework` key names it by.
    pub(crate) id: &'static str,
    /// Every one of these holds.
    every: &'static [Detector],
    /// At least one of these holds, where there are any.
    some: &'static [Detector],
    /// None of these dependencies is there: the preset that supersedes it on Vercel is (Vite supersedes Ionic React).
    superseded_by: &'static [&'static str],
    /// The framework's own build command.
    pub(crate) build: &'static str,
    /// It runs even where `package.json` has a `build` script (Storybook's, as Vercel's preset says).
    pub(crate) build_always: bool,
    /// The folder the build leaves its files in.
    pub(crate) output: &'static str,
    /// Where in that folder they are, when only the build can say (decision 0145).
    pub(crate) within: Option<OutputWithin>,
    /// What Vercel routes for it (decision 0146).
    pub(crate) routes: Option<&'static Routes>,
    /// The program its build runs, which the server fetches as it fetches Node (decision 0157): Hugo's or Zola's.
    pub(crate) program: Option<SiteProgram>,
    /// The system its build runs on in place of the server's (decision 0158): Ruby's, for Jekyll and Middleman.
    pub(crate) system: Option<BuildSystem>,
}

use Detector::{Content, Major, Package as Pkg, Path};

const fn site(
    id: &'static str,
    every: &'static [Detector],
    build: &'static str,
    output: &'static str,
) -> StaticSite {
    StaticSite {
        id,
        every,
        some: &[],
        superseded_by: &[],
        build,
        build_always: false,
        output,
        within: None,
        routes: None,
        program: None,
        system: None,
    }
}

const fn any(
    id: &'static str,
    some: &'static [Detector],
    build: &'static str,
    output: &'static str,
) -> StaticSite {
    StaticSite {
        id,
        every: &[],
        some,
        superseded_by: &[],
        build,
        build_always: false,
        output,
        within: None,
        routes: None,
        program: None,
        system: None,
    }
}

impl StaticSite {
    const fn routed(self, routes: &'static Routes) -> Self {
        Self { routes: Some(routes), ..self }
    }

    const fn running(self, program: SiteProgram) -> Self {
        Self { program: Some(program), ..self }
    }

    const fn on(self, system: BuildSystem) -> Self {
        Self { system: Some(system), ..self }
    }
}

/// Hugo's config, by every name it takes: Vercel's detector reads the first three, and Hugo has named it `hugo.*` since
/// 0.110 (decision 0157).
const HUGO_CONFIG: &[Detector] = &[
    Content("config.yaml", "baseURL"),
    Content("config.toml", "baseURL"),
    Content("config.json", "baseURL"),
    Content("hugo.yaml", "baseURL"),
    Content("hugo.toml", "baseURL"),
    Content("hugo.json", "baseURL"),
];

/// Tried before Create React App, which Ionic React builds with too.
pub(crate) const BEFORE_CRA: &[StaticSite] = &[
    site("gatsby", &[Pkg("gatsby")], "gatsby build", "public").routed(&routes::GATSBY),
    site("hexo", &[Pkg("hexo")], "hexo generate", "public"),
    site("eleventy", &[Pkg("@11ty/eleventy")], "npx @11ty/eleventy", "_site"),
    StaticSite {
        within: Some(OutputWithin::OnlyFolder),
        ..any("docusaurus-2", &[Pkg("@docusaurus/core")], "docusaurus build", "build")
            .routed(&routes::DOCUSAURUS_2)
    },
    StaticSite {
        within: Some(OutputWithin::OnlyFolder),
        ..any("docusaurus", &[Pkg("docusaurus")], "docusaurus-build", "build")
    },
    // Not `preact`, which other frameworks are built on: its command line.
    site("preact", &[Pkg("preact-cli")], "preact build", "build").routed(&routes::SPA),
    any("dojo", &[Pkg("@dojo/framework"), Path(".dojorc")], "dojo build", "output/dist")
        .routed(&routes::DOJO),
    any("ember", &[Pkg("ember-source"), Pkg("ember-cli")], "ember build", "dist").routed(&routes::SPA),
    site("vue", &[Pkg("@vue/cli-service")], "vue-cli-service build", "dist").routed(&routes::VUE),
    site("scully", &[Pkg("@scullyio/init")], "ng build && scully", "dist/static"),
    site("ionic-angular", &[Pkg("@ionic/angular")], "ng build", "www").routed(&routes::SPA),
    StaticSite {
        within: Some(OutputWithin::OnlyFolderOrBrowser),
        ..site("angular", &[Pkg("@angular/cli")], "ng build", "dist").routed(&routes::SPA)
    },
    StaticSite {
        within: Some(OutputWithin::FirstUndotted),
        ..site("polymer", &[Pkg("polymer-cli")], "polymer build", "build").routed(&routes::SPA)
    },
    site("svelte", &[Pkg("svelte"), Pkg("sirv-cli")], "rollup -c", "public").routed(&routes::SPA),
    StaticSite {
        superseded_by: &["vite"],
        ..site("ionic-react", &[Pkg("@ionic/react")], "react-scripts build", "build")
            .routed(&routes::REACT_SCRIPTS)
    },
    any("create-react-app", &[Pkg("react-scripts"), Pkg("react-dev-utils")], "react-scripts build", "build")
        .routed(&routes::REACT_SCRIPTS),
];

/// Tried after Create React App and before Vite.
pub(crate) const BEFORE_VITE: &[StaticSite] = &[
    site("gridsome", &[Pkg("gridsome")], "gridsome build", "dist"),
    site("umijs", &[Pkg("umi")], "umi build", "dist").routed(&routes::SPA),
    site("sapper", &[Pkg("sapper")], "sapper export", "__sapper__/export"),
    site("saber", &[Pkg("saber")], "saber build", "public").routed(&routes::SABER),
    site("stencil", &[Pkg("@stencil/core")], "stencil build", "www").routed(&routes::STENCIL),
    // Its folder is the `publishDir` its config names, read when it is planned.
    any("hugo", HUGO_CONFIG, "hugo --gc", "public").running(SiteProgram::Hugo),
    // Its folder is the `destination` its config names, read when it is planned.
    site("jekyll", &[Path("_config.yml")], "jekyll build", "_site").on(BuildSystem::Ruby),
    any("brunch", &[Pkg("brunch"), Path("brunch-config.js")], "brunch build --production", "public"),
    site("middleman", &[Path("config.rb")], "bundle exec middleman build", "build").on(BuildSystem::Ruby),
    site("zola", &[Content("config.toml", "base_url")], "zola build", "public").running(SiteProgram::Zola),
];

/// Tried after Vite and before Nitro.
pub(crate) const AFTER_VITE: &[StaticSite] = &[
    site("vitepress", &[Pkg("vitepress")], "vitepress build docs", "docs/.vitepress/dist"),
    site("vuepress", &[Pkg("vuepress")], "vuepress build src", "src/.vuepress/dist"),
    site("parcel", &[Pkg("parcel")], "parcel build", "dist").routed(&routes::PARCEL),
    StaticSite {
        every: &[Pkg("sanity")],
        ..any(
            "sanity",
            &[
                Path("sanity.config.js"),
                Path("sanity.config.jsx"),
                Path("sanity.config.ts"),
                Path("sanity.config.tsx"),
            ],
            "sanity build",
            "dist",
        )
        .routed(&routes::SPA)
    },
    StaticSite {
        every: &[Major("@sanity/cli", "2")],
        ..any("sanity-v2", &[Path("sanity.json")], "sanity build", "dist").routed(&routes::SPA)
    },
    // Many apps keep Storybook beside what they deploy, so it comes last, when nothing else is there.
    StaticSite {
        build_always: true,
        ..site("storybook", &[Pkg("storybook")], "storybook build", "storybook-static")
    },
];

/// The first of `sites` this repository uses.
pub(crate) fn detect(
    sites: &'static [StaticSite],
    package: &Package,
    files: &dyn RepoFiles,
) -> Option<&'static StaticSite> {
    sites.iter().find(|site| site.used_by(package, files))
}

/// The first preset that needs no `package.json` this repository uses, with none: one whose program the server fetches
/// (Hugo's or Zola's) or that builds on a system of its own (Jekyll's or Middleman's).
pub(crate) fn detect_without_package(files: &dyn RepoFiles) -> Option<&'static StaticSite> {
    let none = Package::default();
    [BEFORE_CRA, BEFORE_VITE, AFTER_VITE]
        .into_iter()
        .flatten()
        .find(|site| (site.program.is_some() || site.system.is_some()) && site.used_by(&none, files))
}

/// The preset `vercel.json`'s `framework` names.
pub(crate) fn named(id: &str) -> Option<&'static StaticSite> {
    [BEFORE_CRA, BEFORE_VITE, AFTER_VITE].into_iter().flatten().find(|site| site.id == id)
}

impl StaticSite {
    fn used_by(&self, package: &Package, files: &dyn RepoFiles) -> bool {
        let holds = |detector: &Detector| match detector {
            Detector::Package(name) => package.depends_on(name),
            Detector::Major(name, major) => package.version(name).is_some_and(|version| {
                version
                    .strip_prefix('^')
                    .unwrap_or(version)
                    .strip_prefix(major)
                    .is_some_and(|rest| rest.starts_with('.'))
            }),
            Detector::Path(path) => files.exists(path),
            Detector::Content(path, text) => {
                files.read(path).is_some_and(|bytes| bytes.windows(text.len()).any(|w| w == text.as_bytes()))
            }
        };
        self.every.iter().all(holds)
            && (self.some.is_empty() || self.some.iter().any(holds))
            && !self.superseded_by.iter().any(|name| package.depends_on(name))
    }
}
