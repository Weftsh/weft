//! Holds every `/api/tools/*` route in `llms.txt` equal to weft-control-plane and the weft.sh Caddyfile:
//! production serves those APIs from the control plane, proxied by Caddy — never from `web/site/api/`.
//! Also holds the Caddyfile to weft-sh's real nginx-SNI topology (ports 4080/4443, bind 127.0.0.1),
//! and the personal referral short-link redirect (decision 0198) — never a Netlify `_redirects` file.

use std::fs;
use std::path::Path;

use crate::team_sql::rust::code_only;

const LLMS: &str = "web/site/src/pages/llms.txt.ts";
/// Tool API sections live here so `llms.txt.ts` stays under the line limit (decision 0211).
const LLMS_TOOLS: &str = "web/site/src/tools/llms-tools.ts";
const CADDY: &str = ".github/deploy/Caddyfile";
const TOOLS_MOD: &str = "bins/control-plane/src/http/tools/mod.rs";
const SITE_SERVE: &str = "web/site/tests/serve.mjs";
const FORBIDDEN_API_DIR: &str = "web/site/api";
const FORBIDDEN_REDIRECTS: &str = "web/site/public/_redirects";

/// Markers the production Caddyfile must keep so it works behind nginx stream SNI on weft-sh.
const TOPOLOGY_NEEDLES: &[&str] = &[
    "http_port 4080",
    "https_port 4443",
    "auto_https disable_redirects",
    "bind 127.0.0.1",
    "https://weft.sh",
    "https://app.weft.sh",
    "handle /api/tools/*",
    "reverse_proxy 127.0.0.1:4700",
];

/// Referral short links on weft.sh: Caddy must own `/r/<code>` → `/?ref=<code>` (302).
/// `redir *` is required — a bare `redir /?ref=…` is a path matcher and returns empty 200.
const REFERRAL_NEEDLES: &[&str] =
    &["@referral path_regexp ref ^/r/([A-Za-z0-9_-]+)/?$", "redir * /?ref={re.ref.1} 302"];

/// Local site tests must parse the Caddyfile rule, not invent a Netlify `_redirects` stand-in.
const SERVE_NEEDLES: &[&str] = &[".github/deploy/Caddyfile", "referralFromCaddy", "redir *"];

fn collect_tool_paths(text: &str, into: &mut Vec<String>) {
    for piece in text.split("/api/tools/") {
        if piece.as_ptr() == text.as_ptr() {
            continue;
        }
        let name: String =
            piece.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        if name.is_empty() {
            continue;
        }
        let path = format!("/api/tools/{name}");
        if !into.contains(&path) {
            into.push(path);
        }
    }
}

/// Every `/api/tools/<name>` path named in the llms.txt page source (and its tools companion).
fn paths_in_llms(root: &Path) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    let llms = fs::read_to_string(root.join(LLMS)).map_err(|e| format!("{LLMS}: {e}"))?;
    collect_tool_paths(&llms, &mut paths);
    // Companion module holds the per-tool sections when llms.txt.ts would exceed the line limit.
    match fs::read_to_string(root.join(LLMS_TOOLS)) {
        Ok(extra) => collect_tool_paths(&extra, &mut paths),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{LLMS_TOOLS}: {error}")),
    }
    if paths.is_empty() {
        return Err(format!("{LLMS} / {LLMS_TOOLS} name no /api/tools/* routes"));
    }
    Ok(paths)
}

/// A Caddyfile without its comments: a rule taken out by a `#` is no rule. One starts a word, so the `#` of an address is
/// kept.
fn without_comments(caddyfile: &str) -> String {
    let code = |line: &str| {
        let comment = line
            .match_indices('#')
            .map(|(at, _)| line.split_at(at).0)
            .find(|before| !before.ends_with(is_text));
        comment.unwrap_or(line).to_owned() + "\n"
    };
    caddyfile.lines().map(code).collect()
}

fn is_text(c: char) -> bool {
    !c.is_whitespace()
}

fn caddy_matches_weft_sh(root: &Path) -> Vec<String> {
    match fs::read_to_string(root.join(CADDY)) {
        Ok(text) => caddy_rules_missing(&without_comments(&text)),
        Err(error) => vec![format!("{CADDY}: {error}")],
    }
}

fn caddy_rules_missing(text: &str) -> Vec<String> {
    let mut problems: Vec<String> = TOPOLOGY_NEEDLES
        .iter()
        .filter(|needle| !text.contains(*needle))
        .map(|needle| {
            format!("{CADDY}: missing `{needle}` (weft-sh sits behind nginx SNI; Caddy must not bind 80/443)")
        })
        .collect();
    problems.extend(referral_redirect_ok(text));
    problems.extend(beyond_weft_shs_caddy(text));
    problems
}

/// weft.sh runs a Caddy older than 2.8 (its deploys' logs say so), which refuses `fallback_policy` or knows no
/// `proxy_protocol` at all: `install.sh` would stop the deploy with them in it, and every one after it (decision 0211).
fn beyond_weft_shs_caddy(text: &str) -> Option<String> {
    text.split_whitespace().any(|word| word == "proxy_protocol").then(|| {
        format!(
            "{CADDY}: `proxy_protocol` needs a Caddy newer than weft.sh's, so no deploy would go out: the change that \
             brings Caddy 2.8 or later there adds it, and takes this check away (decision 0211)"
        )
    })
}

fn referral_redirect_ok(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for needle in REFERRAL_NEEDLES {
        if !text.contains(needle) {
            problems.push(format!(
                "{CADDY}: missing `{needle}` (decision 0198: weft.sh owns /r/<code>, not Netlify _redirects)"
            ));
        }
    }
    // The production footgun: `redir /?ref=…` without `*` is a path matcher and returns empty 200.
    if text.contains("redir /?ref=") && !text.contains("redir * /?ref=") {
        problems.push(format!(
            "{CADDY}: use `redir * /?ref={{re.ref.1}} 302` — bare `redir /?ref=…` is a path matcher (empty 200)"
        ));
    }
    problems
}

fn site_serve_mirrors_caddy(root: &Path) -> Vec<String> {
    let text = match fs::read_to_string(root.join(SITE_SERVE)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{SITE_SERVE}: {error}")],
    };
    SERVE_NEEDLES
        .iter()
        .filter(|needle| !text.contains(*needle))
        .map(|needle| {
            format!(
                "{SITE_SERVE}: missing `{needle}` (local serve must parse {CADDY}, not invent Netlify redirects)"
            )
        })
        .collect()
}

/// Every tool is behind the one limit on what a visitor may ask of it: axum puts a `route_layer` on the routes before
/// it alone, so one added after it, by `.route(`, `.merge(` or any other way, would have none. So nothing comes after it.
fn every_tool_is_limited(text: &str) -> Vec<String> {
    // Only code, with no space or line's end in it, so that rustfmt may lay the call out as it likes.
    let code: String = code_only(text).split_whitespace().collect();
    let limit = ".route_layer(middleware::from_fn_with_state(state.clone(),within_rate::<S>))";
    match code.split_once(limit) {
        Some((tools, after)) if tools.contains(".route(") && after.starts_with('}') => Vec::new(),
        _ => vec![format!(
            "{TOOLS_MOD}: every tool comes before the one `.route_layer(` that holds visitors to a rate (`within_rate`), \
             and nothing comes after it"
        )],
    }
}

fn control_plane_serves(text: &str, path: &str) -> Result<(), String> {
    // Paths are string constants in tools/mod.rs (`"/api/tools/..."`).
    if !text.contains(&format!("\"{path}\"")) {
        return Err(format!(
            "{path} is in llms.txt but not in {TOOLS_MOD}: serve it from weft-control-plane"
        ));
    }
    Ok(())
}

/// Static check: llms.txt tool routes ↔ control plane ↔ Caddy; no Vercel Edge handlers under web/site/api/;
/// referral short links live in the Caddyfile (and the local serve mirrors it), never in `_redirects`.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    if root.join(FORBIDDEN_API_DIR).exists() {
        problems.push(format!(
            "{FORBIDDEN_API_DIR}/ must not exist: weft.sh tools APIs are weft-control-plane routes, \
             proxied by Caddy (see {CADDY})"
        ));
    }
    if root.join(FORBIDDEN_REDIRECTS).exists() {
        problems.push(format!(
            "{FORBIDDEN_REDIRECTS} must not exist: weft.sh is served by Caddy from {CADDY}, \
             which never reads Netlify _redirects (decision 0198)"
        ));
    }
    problems.extend(caddy_matches_weft_sh(root));
    problems.extend(site_serve_mirrors_caddy(root));
    let tools = fs::read_to_string(root.join(TOOLS_MOD)).unwrap_or_default();
    problems.extend(every_tool_is_limited(&tools));
    match paths_in_llms(root) {
        Ok(paths) => {
            for path in paths {
                if let Err(error) = control_plane_serves(&tools, &path) {
                    problems.push(error);
                }
            }
        }
        Err(error) => problems.push(error),
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn llms_paths_are_served_and_proxied_in_this_tree() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        assert_eq!(shape(root), Vec::<String>::new(), "{:?}", shape(root));
    }

    #[test]
    fn caddyfile_keeps_weft_sh_nginx_sni_topology() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        assert_eq!(caddy_matches_weft_sh(root), Vec::<String>::new());
    }

    #[test]
    fn caddyfile_owns_the_referral_short_link_redirect() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let text = fs::read_to_string(root.join(CADDY)).expect("Caddyfile");
        assert_eq!(referral_redirect_ok(&text), Vec::<String>::new());
        assert!(!root.join(FORBIDDEN_REDIRECTS).exists(), "{FORBIDDEN_REDIRECTS} must stay gone");
        assert_eq!(site_serve_mirrors_caddy(root), Vec::<String>::new());
    }

    #[test]
    fn a_tool_outside_the_limit_is_refused() {
        let limit = "        .route_layer(middleware::from_fn_with_state(state.clone(), within_rate::<S>))\n";
        let route = "        .route(VPS_SIZE, post(vps_size::size::<S>))\n";
        let limited = |rest: &str| every_tool_is_limited(&format!("{route}{rest}}}\n"));
        assert_eq!(limited(limit), Vec::<String>::new());
        for after in [
            route,
            "        .merge(more_tools())\n",
            "        .nest(\"/api/tools\", more_tools())\n",
            "        .route_service(VPS_SIZE, service)\n",
        ] {
            assert_eq!(limited(&format!("{limit}{after}")).len(), 1, "added after it: {after}");
        }
        assert_eq!(limited("").len(), 1, "no limit at all");
        let broken =
            limit.replace("(state", "(\n            state").replace(" within", "\n            within");
        assert_eq!(limited(&broken), Vec::<String>::new(), "over lines");
        for said in
            [format!("// it's off:{limit}"), format!("/* {limit} */"), format!("let x = \"{limit}\";\n")]
        {
            assert_eq!(limited(&said).len(), 1, "no code: {said}");
        }
        assert_eq!(
            limited(&format!("{limit}        // {route}")),
            Vec::<String>::new(),
            "a route in a comment is none"
        );
    }

    #[test]
    fn a_caddyfile_rule_in_a_comment_is_no_rule() {
        let rules: String =
            TOPOLOGY_NEEDLES.iter().chain(REFERRAL_NEEDLES).map(|rule| format!("\t{rule}\n")).collect();
        assert_eq!(caddy_rules_missing(&without_comments(&rules)), Vec::<String>::new());
        for comment in ["#", "\t# ", "\ttls # the \"old\" way: "] {
            let off = rules.replace("\thandle /api/tools/*", &format!("{comment}handle /api/tools/*"));
            let found = caddy_rules_missing(&without_comments(&off));
            assert!(found.len() == 1 && found[0].contains("handle /api/tools/*"), "{comment}: {found:?}");
        }
        assert_eq!(without_comments("redir /a#b 302 # why"), "redir /a#b 302 \n");
    }

    /// The block that would have stopped every deploy at weft.sh's Caddy, as it stood in the Caddyfile.
    #[test]
    fn the_caddyfile_asks_nothing_weft_shs_caddy_cannot_do() {
        let block = "\t\tlistener_wrappers {\n\t\t\tproxy_protocol {\n\t\t\t\tallow 127.0.0.1/32\n\t\t\t\tfallback_policy \
                     skip\n\t\t\t}\n\t\t\ttls\n\t\t}\n";
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let ours = fs::read_to_string(root.join(CADDY)).expect("Caddyfile");
        assert_eq!(caddy_rules_missing(&without_comments(&ours)), Vec::<String>::new());
        let found = caddy_rules_missing(&without_comments(&format!("{ours}{block}")));
        assert!(found.len() == 1 && found[0].contains("`proxy_protocol`"), "{found:?}");
        assert_eq!(caddy_rules_missing(&without_comments(&format!("{ours}# proxy_protocol\n"))).len(), 0);
    }

    #[test]
    fn bare_redir_without_star_is_refused() {
        let broken = "handle @referral {\n\tredir /?ref={re.ref.1} 302\n}\n";
        let problems = referral_redirect_ok(broken);
        assert!(problems.iter().any(|p| p.contains("redir *")), "{problems:?}");
    }
}
