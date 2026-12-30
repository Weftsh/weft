//! The marketing site's gate (`web/site`): install from the lockfile, build, the browser tests (every call
//! to action sends its event, axe finds nothing, phones fit), then Lighthouse (performance and
//! accessibility at least 95, LCP under 1.5 s on a phone) on the pages a change can move. Needs pnpm (corepack gives
//! the pinned one) and a Chrome: `CHROME_PATH`, else Google Chrome where GitHub's runners and this repo's sandbox keep
//! it.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::gates::{self, Mode, has_tool, missing};
use crate::metadata::cargo;
use crate::web_suites::Suite;

const CHROME: &str = "/usr/bin/google-chrome";

/// Inputs of the site that move one page or none: each guide is rendered at a page of its own and read by no other
/// (`web/site/src/pages/docs/[guide].astro`); other docs (decisions, runbooks), the agent skill, the dashboard's
/// `src/`, and the repository copy files (`CONTRIBUTING.md`, `CLAUDE.md`, `ROADMAP.md`) are copy whose words the
/// static checks read (`licence_words.rs`), which Lighthouse never judges. More-specific `docs/` paths must come before
/// `docs/`. The commands the tools give (`site_tools.txt`) and what the domain answers for a cron schedule
/// (`cron_answers.json`) are read by the site's own tests and built into no page, and what answers the tools' pages is asked by pages Lighthouse does not measure.
const ONE_PAGE: [(&str, Option<&str>); 14] = [
    ("docs/quick-start.md", Some("/docs/quick-start")),
    ("docs/guide.md", Some("/docs/guide")),
    ("docs/self-hosting.md", Some("/docs/self-hosting")),
    ("docs/", None),
    ("README.md", Some("/docs")),
    ("skills/", None),
    ("bins/cli/src/site_tools.txt", None),
    ("crates/domain/src/cron", None),
    ("bins/control-plane/src/http/tools/", None),
    ("crates/adapters/config-vercel/", None),
    ("web/dashboard/src/", None),
    ("CONTRIBUTING.md", None),
    ("CLAUDE.md", None),
    ("ROADMAP.md", None),
];

/// The pages Lighthouse judges (it takes about ten seconds a page on CI's runner).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pages {
    /// Every page `web/site/tests/lighthouse.mjs` names.
    Every,
    /// Only these, when the guides and the skill are all of the site's inputs that changed; none for the skill alone.
    Only(BTreeSet<&'static str>),
}

impl Pages {
    /// The pages `changed`, the files that reach the site's gate, can move.
    pub(crate) fn of<'a>(changed: impl IntoIterator<Item = &'a String>) -> Self {
        let mut pages = BTreeSet::new();
        for file in changed {
            match ONE_PAGE.iter().find(|(input, _)| file.starts_with(input)) {
                Some((_, page)) => pages.extend(*page),
                None => return Self::Every,
            }
        }
        Self::Only(pages)
    }
}

pub(crate) fn gate(root: &Path, mode: Mode, pages: &Pages) -> Result {
    if !has_tool("pnpm", &["--version"]) {
        return missing("pnpm (Node 22 and `corepack enable`)", mode);
    }
    let Some(chrome) = chrome() else { return missing("Chrome (set CHROME_PATH)", mode) };
    let web = root.join("web");
    let site = web.join("site");
    let env = [("CHROME_PATH", chrome.as_str())];
    // Site Playwright proxies /api/tools/* to weft-control-plane (same as Caddy on weft.sh).
    let control_plane = root.join("target/debug/weft-control-plane");
    if !control_plane.exists() {
        println!("  building weft-control-plane for site tools API");
        gates::run(root, &cargo(), &["build", "--locked", "-p", "weft-control-plane"])?;
    }
    pnpm(&web, &["install", "--frozen-lockfile", "--prefer-offline"], &env)?;
    Suite::Guardrails.run(root, &[])?;
    pnpm(&site, &["run", "build"], &env)?;
    Suite::Site.run(root, &env)?;
    match pages {
        Pages::Every => pnpm(&site, &["run", "lighthouse"], &env),
        Pages::Only(pages) if pages.is_empty() => {
            println!("Lighthouse: none of the pages it measures is built from what changed");
            Ok(())
        }
        Pages::Only(pages) => {
            let only = pages.iter().copied().collect::<Vec<_>>().join(",");
            println!("Lighthouse: only {only}, the pages this change can move");
            pnpm(
                &site,
                &["run", "lighthouse"],
                &[("CHROME_PATH", chrome.as_str()), ("WEFT_LIGHTHOUSE_PAGES", &only)],
            )
        }
    }
}

/// The Chrome the browser tests use: `CHROME_PATH`, else Google Chrome where GitHub's runners keep it.
pub(crate) fn chrome() -> Option<String> {
    std::env::var("CHROME_PATH")
        .ok()
        .filter(|p| Path::new(p).exists())
        .or_else(|| Path::new(CHROME).exists().then(|| CHROME.to_owned()))
}

/// `pnpm <args>` in `dir`, with `env` set, never stopping to ask whether corepack may download pnpm.
pub(crate) fn pnpm(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Result {
    let status = pnpm_command(dir, args, env)?.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`pnpm {}` in {} exited with {status}", args.join(" "), dir.display()).into())
    }
}

fn pnpm_command(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<Command> {
    let mut command = gates::command(dir, "pnpm", args, env)?;
    command.env("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0");
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The web's tests start here, and not by `gates::run_with`: they too leave the repository a commit is made in alone.
    #[test]
    fn pnpm_is_not_told_which_repository_a_commit_is_made_in() {
        let told = [("GIT_DIR", "/ours/.git"), ("GIT_INDEX_FILE", "/ours/.git/index")];
        let command = pnpm_command(Path::new("."), &["run", "test"], &told).unwrap();
        for (name, _) in told {
            assert!(
                command.get_envs().any(|(key, value)| key == name && value.is_none()),
                "{name} reaches pnpm"
            );
        }
    }

    fn of(changed: &[&str]) -> Pages {
        Pages::of(&changed.iter().map(|file| (*file).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn judges_only_the_page_a_guide_renders() {
        assert_eq!(of(&["docs/guide.md"]), Pages::Only(BTreeSet::from(["/docs/guide"])));
        assert_eq!(of(&["docs/quick-start.md"]), Pages::Only(BTreeSet::from(["/docs/quick-start"])));
        assert_eq!(of(&["README.md"]), Pages::Only(BTreeSet::from(["/docs"])));
        assert_eq!(
            of(&["docs/self-hosting.md", "docs/guide.md"]),
            Pages::Only(BTreeSet::from(["/docs/guide", "/docs/self-hosting"]))
        );
    }

    #[test]
    fn judges_no_page_for_the_skill_it_serves_as_text() {
        assert_eq!(of(&["skills/weft/reference.md", "skills/weft/SKILL.md"]), Pages::Only(BTreeSet::new()));
    }

    #[test]
    fn judges_every_page_once_anything_else_of_the_site_changes() {
        for other in ["web/site/src/layouts/Base.astro", "web/pnpm-lock.yaml", "xtask/src/site.rs"] {
            assert_eq!(of(&["docs/guide.md", other]), Pages::Every, "{other}");
        }
    }

    #[test]
    fn judges_no_page_for_other_docs_the_licence_gate_reads() {
        assert_eq!(
            of(&["docs/decisions/0213-mcp-weft-sh-keyless-and-directory.md", "docs/e2e.md"]),
            Pages::Only(BTreeSet::new())
        );
        assert_eq!(
            of(&["docs/guide.md", "docs/decisions/0104-docs-on-weft-sh.md"]),
            Pages::Only(BTreeSet::from(["/docs/guide"])),
            "a guide still names its page when other docs change beside it"
        );
    }

    #[test]
    fn judges_no_page_for_licence_copy_outside_rendered_guides() {
        for path in [
            "web/dashboard/src/reveal.tsx",
            "CONTRIBUTING.md",
            "CLAUDE.md",
            "ROADMAP.md",
            "skills/weft/SKILL.md",
        ] {
            assert_eq!(of(&[path]), Pages::Only(BTreeSet::new()), "{path}");
        }
    }
}
