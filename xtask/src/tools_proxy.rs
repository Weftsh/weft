//! Holds every `/api/tools/*` route in `llms.txt` equal to weft-control-plane and the weft.sh Caddyfile:
//! production serves those APIs from the control plane, proxied by Caddy — never from `web/site/api/`.

use std::fs;
use std::path::Path;

const LLMS: &str = "web/site/src/pages/llms.txt.ts";
const CADDY: &str = ".github/deploy/Caddyfile";
const TOOLS_MOD: &str = "bins/control-plane/src/http/tools/mod.rs";
const FORBIDDEN_API_DIR: &str = "web/site/api";

/// Every `/api/tools/<name>` path named in the llms.txt page source.
fn paths_in_llms(root: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(root.join(LLMS)).map_err(|e| format!("{LLMS}: {e}"))?;
    let mut paths = Vec::new();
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
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    if paths.is_empty() {
        return Err(format!("{LLMS} names no /api/tools/* routes"));
    }
    Ok(paths)
}

fn caddy_proxies_tools(root: &Path) -> Result<(), String> {
    let text = fs::read_to_string(root.join(CADDY)).map_err(|e| format!("{CADDY}: {e}"))?;
    let has_handle = text.contains("handle /api/tools/*") || text.contains("handle_path /api/tools/*");
    let has_proxy = text.contains("reverse_proxy") && text.contains("4700");
    if !has_handle || !has_proxy {
        return Err(format!(
            "{CADDY} must `handle /api/tools/*` with `reverse_proxy` to weft-control-plane on :4700"
        ));
    }
    Ok(())
}

fn control_plane_serves(root: &Path, path: &str) -> Result<(), String> {
    let text = fs::read_to_string(root.join(TOOLS_MOD)).map_err(|e| format!("{TOOLS_MOD}: {e}"))?;
    // Paths are string constants in tools/mod.rs (`"/api/tools/..."`).
    if !text.contains(&format!("\"{path}\"")) {
        return Err(format!(
            "{path} is in llms.txt but not in {TOOLS_MOD}: serve it from weft-control-plane"
        ));
    }
    Ok(())
}

/// Static check: llms.txt tool routes ↔ control plane ↔ Caddy; no Vercel Edge handlers under web/site/api/.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    if root.join(FORBIDDEN_API_DIR).exists() {
        problems.push(format!(
            "{FORBIDDEN_API_DIR}/ must not exist: weft.sh tools APIs are weft-control-plane routes, \
             proxied by Caddy (see {CADDY})"
        ));
    }
    if let Err(error) = caddy_proxies_tools(root) {
        problems.push(error);
    }
    match paths_in_llms(root) {
        Ok(paths) => {
            for path in paths {
                if let Err(error) = control_plane_serves(root, &path) {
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
}
