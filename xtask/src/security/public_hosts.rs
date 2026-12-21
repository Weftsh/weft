//! What each public name in the hosted Caddyfile passes on to the control plane. The control plane answers its whole
//! API, the agents' calls and the dashboard on any name that reaches it, so a name made for one thing (`mcp.weft.sh`,
//! for MCP) and proxied whole is a second front door to all the rest: one that no rate limit, cookie or header chosen
//! for `app.weft.sh` was written with in mind. Each name is listed here with the paths it passes on, and one that is
//! not listed, or passes on more or less than that, fails.

use std::fs;
use std::path::Path;

const CADDY: &str = ".github/deploy/Caddyfile";
/// The port the control plane listens on there, however a line names the machine.
const CONTROL_PLANE: &str = ":4700";

/// What `mcp.weft.sh` is for: MCP with a token and without, how a client finds out where to sign in (at app.weft.sh, which
/// that names), and whether it is up (decision 0213).
pub(super) const MCP_PATHS: &[&str] = &["/.well-known/*", "/healthz", "/v1/mcp", "/v1/mcp/keyless"];

/// The names that reach the control plane, and the paths each passes on: none for the one that passes on them all.
const PASSED_ON: &[(&str, &[&str])] = &[
    ("https://app.weft.sh", &[]),
    ("https://weft.sh", &["/api/tools/*"]),
    ("https://mcp.weft.sh", MCP_PATHS),
];

/// The paths each proxy to the control plane is held to, with the name it is under, in the file's order. A path matcher
/// is read where Caddy takes one: named (`@mcp path /a /b`, then `handle @mcp {`) or written out (`handle /a/* {`), on
/// the proxy itself or on what it stands in. One this does not read (`not`, an expression) counts as every path.
fn proxies(text: &str) -> Vec<(String, Vec<String>)> {
    let mut open: Vec<Vec<&str>> = Vec::new();
    let mut named: Vec<(&str, Vec<String>)> = Vec::new();
    let mut found = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().take_while(|word| !word.starts_with('#')).collect();
        if let ["reverse_proxy", arguments @ ..] = words.as_slice()
            && arguments.iter().any(|to| to.ends_with(CONTROL_PLANE))
        {
            let site = open.first().map(|site| site.join(" ")).unwrap_or_default();
            let within = open.iter().skip(1).filter_map(|block| block.get(1)).chain(arguments.first());
            let held = within.rev().find_map(|matcher| {
                if matcher.starts_with('/') && *matcher != "/*" {
                    return Some(vec![(*matcher).to_owned()]);
                }
                named.iter().find(|(name, _)| name == matcher).map(|(_, paths)| paths.clone())
            });
            found.push((site, held.unwrap_or_default()));
        }
        match words.as_slice() {
            ["}"] => {
                open.pop();
                if open.is_empty() {
                    named.clear();
                }
            }
            [name, "path", paths @ ..] if name.starts_with('@') => {
                named.push((name, paths.iter().map(ToString::to_string).collect()));
            }
            [before @ .., "{"] => open.push(before.to_vec()),
            _ => {}
        }
    }
    found
}

fn problems(text: &str) -> Vec<String> {
    let found = proxies(text);
    let mut problems = Vec::new();
    for (site, _) in &found {
        if !PASSED_ON.iter().any(|(known, _)| known == site) {
            problems.push(format!(
                "{CADDY}: `{site}` reaches the control plane: list the paths it passes on in \
                 xtask/src/security/public_hosts.rs, so it is not a second door to the whole API"
            ));
        }
    }
    for (site, wanted) in PASSED_ON {
        let mut paths: Vec<&str> = Vec::new();
        let (mut reached, mut whole) = (false, false);
        for (_, held) in found.iter().filter(|(found, _)| found == site) {
            reached = true;
            whole |= held.is_empty();
            paths.extend(held.iter().map(String::as_str));
        }
        paths.sort_unstable();
        if !reached || whole != wanted.is_empty() || (!whole && paths != *wanted) {
            let list = |paths: &[&str]| {
                if paths.is_empty() { "everything".to_owned() } else { paths.join(" ") }
            };
            let does = if whole { "everything".to_owned() } else { paths.join(" ") };
            problems.push(format!(
                "{CADDY}: `{site}` passes on `{does}` to the control plane, not `{}` (xtask/src/security/public_hosts.rs)",
                list(wanted)
            ));
        }
    }
    problems
}

pub(crate) fn shape(root: &Path) -> Vec<String> {
    match fs::read_to_string(root.join(CADDY)) {
        Ok(text) => problems(&text),
        Err(error) => vec![format!("{CADDY}: {error}")],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caddyfile() -> String {
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(CADDY)).unwrap()
    }

    #[test]
    fn the_mcp_host_proxies_only_mcp_discovery_and_health() {
        let mcp: Vec<_> =
            proxies(&caddyfile()).into_iter().filter(|(site, _)| site == "https://mcp.weft.sh").collect();
        let paths = ["/v1/mcp", "/v1/mcp/keyless", "/.well-known/*", "/healthz"].map(str::to_owned).to_vec();
        assert_eq!(mcp, [("https://mcp.weft.sh".to_owned(), paths)]);
        assert_eq!(problems(&caddyfile()), Vec::<String>::new());
    }

    /// The block as `da5f4340` shipped it.
    #[test]
    fn a_name_of_its_own_that_passes_on_everything_is_refused() {
        let app = "https://app.weft.sh {\n\treverse_proxy 127.0.0.1:4700\n}\n";
        let site = "https://weft.sh {\n\thandle /api/tools/* {\n\t\treverse_proxy 127.0.0.1:4700\n\t}\n}\n";
        let shipped = "https://mcp.weft.sh {\n\tbind 127.0.0.1\n\t# Health and discovery are answered by the control \
                       plane; MCP is POST /v1/mcp only.\n\treverse_proxy 127.0.0.1:4700\n}\n";
        let said = problems(&format!("{app}{site}{shipped}"));
        assert!(
            matches!(said.as_slice(), [one] if one.contains("`https://mcp.weft.sh` passes on `everything`")),
            "{said:?}"
        );
        let said = problems(&format!("{}{}", caddyfile(), app.replace("app.", "status.")));
        assert!(
            matches!(said.as_slice(), [one] if one.contains("`https://status.weft.sh` reaches")),
            "{said:?}"
        );
    }

    #[test]
    fn a_matcher_that_holds_nothing_counts_as_every_path() {
        for matcher in ["", "* ", "/* ", "@not_here ", "@late "] {
            let text = format!(
                "https://a.weft.sh {{\n\treverse_proxy {matcher}localhost:4700 {{\n\t}}\n}}\n@late path /x\n"
            );
            assert_eq!(proxies(&text), [("https://a.weft.sh".to_owned(), Vec::new())], "{matcher:?}");
        }
        let held = "https://a.weft.sh {\n\t@b path /x /y/*\n\treverse_proxy @b 127.0.0.1:4700\n}\n";
        assert_eq!(
            proxies(held),
            [("https://a.weft.sh".to_owned(), vec!["/x".to_owned(), "/y/*".to_owned()])]
        );
    }
}
