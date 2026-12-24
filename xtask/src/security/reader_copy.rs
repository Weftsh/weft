//! What Weft's own pages and guides tell a reader to type, held to two things that a page can get wrong with every test
//! green, because nobody runs a page. An MCP address with no path is not one: `https://mcp.weft.sh` alone answers 404,
//! so a client given it never connects. And a project made from a repository of Weft's own deploys whatever Weft pushes
//! there next, on the reader's server and with the reader's variables: a page says to fork it first.

use std::fs;
use std::path::Path;

use super::public_hosts::MCP_PATHS;

const READ: [&str; 6] =
    ["web/site/src/", "web/dashboard/src/", "skills/", "docs/guide.md", "docs/self-hosting.md", "README.md"];
const MCP_HOST: &str = "https://mcp.weft.sh";
const OURS: &str = "--repo weftsh/";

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

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|file| READ.iter().any(|read| file.starts_with(read)))
        .filter_map(|file| Some(problems(file, &fs::read_to_string(root.join(file)).ok()?)))
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STARTER: &str = "web/site/src/content-starter.ts";

    #[test]
    fn the_starter_quick_start_deploys_the_visitors_own_copy() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let text = fs::read_to_string(root.join(STARTER)).unwrap();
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
}
