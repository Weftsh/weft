//! What Weft's own pages, guides and skills tell a reader to do, held to three things that one can get wrong with every
//! test green, because nobody runs a page. An MCP address with no path is not one: `https://mcp.weft.sh` alone answers
//! 404, so a client given it never connects. A project made from a repository of Weft's own deploys whatever Weft pushes
//! there next, on the reader's server and with the reader's variables: a page says to fork it first. And GitHub answers
//! 404 for Weft's starter until its repository is public: a guide or a skill that names it says so for as long as
//! `STARTER_PUBLIC`, which /starter follows, is false, and no longer.

use std::fs;
use std::path::Path;

use super::public_hosts::MCP_PATHS;

const PAGES: [&str; 2] = ["web/site/src/", "web/dashboard/src/"];
/// Text that cannot read a flag of the site's.
const GUIDES: [&str; 6] = [
    "skills/",
    "crates/contracts/src/mcp_skills_content/",
    "docs/quick-start.md",
    "docs/guide.md",
    "docs/self-hosting.md",
    "README.md",
];
const MCP_HOST: &str = "https://mcp.weft.sh";
const OURS: &str = "--repo weftsh/";
/// Where the site says whether anyone can open the starter's repository.
const STARTER: &str = "web/site/src/content-starter.ts";
const STARTER_REPO: &str = "weftsh/weft-starter";
const NOT_PUBLIC: &str = "is not public yet";

fn problems(file: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (at, line) in
        text.lines().enumerate().filter(|(_, line)| line.contains(MCP_HOST) || line.contains("--repo"))
    {
        let at = format!("{file}:{}", at + 1);
        for after in line.split(MCP_HOST).skip(1) {
            let path: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
                .collect();
            let path = path.trim_end_matches('.');
            let served = MCP_PATHS.iter().any(|known| match known.strip_suffix('*') {
                Some(under) => path.starts_with(under),
                None => path == *known,
            });
            if !served {
                problems.push(format!(
                    "{at}: `{MCP_HOST}{path}` answers 404: an MCP client is given `{MCP_HOST}/v1/mcp`"
                ));
            }
        }
        if line.contains("projects create") && line.to_ascii_lowercase().contains(OURS) {
            problems.push(format!(
                "{at}: a reader's project deploys from the reader's own copy: with a repository of Weft's, whatever \
                 Weft pushes there next goes live on their server"
            ));
        }
    }
    problems
}

/// What `STARTER_PUBLIC` is in `text`, the site's; nothing when it is not there as a plain `true` or `false`.
fn starter_public(text: &str) -> Option<bool> {
    text.lines().find_map(|line| {
        let (kind, value) = line.strip_prefix("export const STARTER_PUBLIC")?.split_once('=')?;
        let named = matches!(kind.trim(), "" | ": boolean");
        named.then(|| value.split(';').next()?.trim().parse().ok()).flatten()
    })
}

/// What is wrong with what `text` says of the starter, whose repository is `public` or not.
fn of_the_starter(file: &str, text: &str, public: bool) -> Option<String> {
    let said = text.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    if !said.contains(STARTER_REPO) || said.contains(NOT_PUBLIC) != public {
        return None;
    }
    Some(if public {
        format!(
            "{file}: says that Weft's starter \"{NOT_PUBLIC}\", and STARTER_PUBLIC in {STARTER} says it is"
        )
    } else {
        format!(
            "{file}: names Weftsh/weft-starter, which nobody can open while STARTER_PUBLIC in {STARTER} is false: \
             say that it \"{NOT_PUBLIC}\", and what to do until it is"
        )
    })
}

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    in_all(files, |file| fs::read_to_string(root.join(file)).ok())
}

/// What is wrong in those of `files` that a reader is told by, whose texts `read` gives.
fn in_all(files: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let under = |file: &str, read: &[&str]| read.iter().any(|read| file.starts_with(read));
    let public = read(STARTER).and_then(|text| starter_public(&text));
    let mut found = Vec::new();
    if public.is_none() {
        found.push(format!(
            "{STARTER}: no `export const STARTER_PUBLIC: boolean = true;` or `= false;` can be read here, so what the \
             guides and skills say of the starter is held to nothing"
        ));
    }
    for file in files {
        let guide = under(file, &GUIDES);
        if !guide && !under(file, &PAGES) {
            continue;
        }
        let Some(text) = read(file) else { continue };
        found.extend(problems(file, &text));
        found.extend(public.filter(|_| guide).and_then(|public| of_the_starter(file, &text, public)));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKILL: &str = "crates/contracts/src/mcp_skills_content/weft-starter.md";
    /// The skill's lines that name the repository and say to fork it, as `d47fb422` had them.
    const SKILL_ONCE: &str = "\
`Weftsh/weft-starter` is an Nx monorepo under the MIT licence. It has three apps, each with a Dockerfile of its own and so
each a project on Weft: `apps/web` (Vite and React, served by nginx), `apps/api` (Hono) and `apps/worker` (BullMQ, which
answers no requests). What is on Weft for it is described at https://weft.sh/starter.

## Steps

1. Your person forks the repository on GitHub, so that their projects deploy a copy they can change, and clones the fork.
";

    #[test]
    fn the_starter_quick_start_deploys_the_visitors_own_copy() {
        let text = fs::read_to_string(crate::own_tree::file(STARTER)).unwrap();
        assert_eq!(problems(STARTER, &text), Vec::<String>::new());
        let making: Vec<&str> = text.lines().filter(|line| line.contains("weft projects create")).collect();
        assert_eq!(making.len(), 3, "a project for each app: {making:?}");
        assert!(making.iter().all(|line| line.contains("--repo YOUR-LOGIN/YOUR-REPO ")), "{making:?}");
        assert!(
            !text.to_ascii_lowercase().contains("git clone https://github.com/weftsh/"),
            "nor clones ours"
        );
    }

    /// The lines as `da5f4340` shipped them.
    #[test]
    fn an_mcp_address_with_no_path_and_a_project_of_weftsh_are_refused() {
        let said = problems(
            STARTER,
            "body: \".cursor/mcp.json is pre-wired to https://mcp.weft.sh for AI coding agents.\",\n\
             a: \"Yes. .cursor/mcp.json points at https://mcp.weft.sh, so an agent with a Weft token can deploy\",\n\
             \"weft projects create weft-starter-web --repo Weftsh/weft-starter --dockerfile apps/web/Dockerfile\",\n",
        );
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(
            said[0].contains(":1: `https://mcp.weft.sh` answers 404") && said[2].contains(":3: "),
            "{said:?}"
        );
    }

    #[test]
    fn an_address_that_is_served_and_a_check_of_wefts_own_release_are_not() {
        let fine = "https://mcp.weft.sh/v1/mcp. https://mcp.weft.sh/v1/mcp/keyless, `https://mcp.weft.sh/healthz`\n\
                    https://mcp.weft.sh/.well-known/mcp.json\n\
                    gh attestation verify <file> --repo Weftsh/weft\nweft projects create shop --repo acme/shop\n";
        assert_eq!(problems("docs/self-hosting.md", fine), Vec::<String>::new());
    }

    #[test]
    fn a_guide_that_names_the_starter_says_it_is_not_public_until_it_is() {
        let address = "Start from https://github.com/Weftsh/weft-starter.\n";
        let cased = "Fork `weftsh/Weft-Starter` first.\n";
        for silent in [SKILL_ONCE, address, cased] {
            let said = of_the_starter(SKILL, silent, false).unwrap();
            assert!(said.starts_with(SKILL) && said.contains("say that it \"is not public yet\""), "{said}");
            assert_eq!(of_the_starter(SKILL, silent, true), None, "{silent}");
        }
        for says in ["`Weftsh/weft-starter` is not public yet.", "Weftsh/weft-starter is not\n  public yet."]
        {
            assert_eq!(of_the_starter(SKILL, says, false), None, "{says}");
            let said = of_the_starter(SKILL, says, true).unwrap();
            assert!(said.contains("STARTER_PUBLIC in web/site/src/content-starter.ts says it is"), "{said}");
        }
        for public in [true, false] {
            assert_eq!(of_the_starter("README.md", "The registry is not public yet.", public), None);
        }
    }

    #[test]
    fn the_flag_is_read_as_the_site_has_it_and_as_nothing_when_it_is_not_plain() {
        let site = fs::read_to_string(crate::own_tree::file(STARTER)).unwrap();
        assert!(starter_public(&site).is_some());
        assert_eq!(starter_public("export const STARTER_PUBLIC: boolean = true;\n"), Some(true));
        assert_eq!(starter_public("export const STARTER_PUBLIC = false; // for now\n"), Some(false));
        for none in [
            "",
            "// export const STARTER_PUBLIC: boolean = true;\n",
            "export const STARTER_PUBLIC_SINCE = true;\n",
            "export const STARTER_PUBLIC: boolean = isPublic();\n",
        ] {
            assert_eq!(starter_public(none), None, "{none}");
        }
    }

    /// Which files are read, and what a flag that cannot be read does.
    #[test]
    fn the_skills_mcp_serves_are_read_and_a_flag_that_cannot_be_is_said() {
        let files = [SKILL, STARTER, "docs/decisions/0001-a.md"].map(str::to_owned);
        let skill = format!("{SKILL_ONCE}\nhttps://mcp.weft.sh\nweft projects create a --repo Weftsh/a\n");
        let said = |flag: Option<&str>| {
            in_all(&files, |file| match file {
                SKILL => Some(skill.clone()),
                STARTER => flag.map(|flag| format!("// Weftsh/weft-starter\n{flag}\n")),
                _ => Some(SKILL_ONCE.to_owned()),
            })
        };
        for unread in [None, Some("export const STARTER_PUBLIC: boolean = isPublic();")] {
            let said = said(unread);
            assert_eq!(said.len(), 3, "{said:?}");
            assert!(said[0].contains("STARTER_PUBLIC") && said[0].contains("can be read here"), "{said:?}");
        }
        let private = said(Some("export const STARTER_PUBLIC: boolean = false;"));
        assert_eq!(private.len(), 3, "{private:?}");
        assert!(private.iter().all(|problem| problem.starts_with(SKILL)), "{private:?}");
        assert!(private[2].contains("is not public yet"), "{private:?}");
        assert_eq!(said(Some("export const STARTER_PUBLIC: boolean = true;")).len(), 2);
    }
}
