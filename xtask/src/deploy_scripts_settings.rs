//! What the deploy tells the hosted control plane (`.github/deploy/control-plane.conf`, a drop-in of its systemd unit):
//! public settings alone, each named here, and no name a client connects to that Caddy does not serve.

use std::path::Path;

pub(super) const CONF: &str = ".github/deploy/control-plane.conf";
const CADDYFILE: &str = ".github/deploy/Caddyfile";

/// The settings that may stand in a public repository. A secret is set on the server, in `/etc/weft/control-plane.env`.
const PUBLIC: &[&str] = &["WEFT_MCP_URL"];

pub(super) fn shape(root: &Path) -> Vec<String> {
    let read =
        |rel: &str| std::fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel} cannot be read: {e}"));
    match (read(CONF), read(CADDYFILE)) {
        (Ok(conf), Ok(caddyfile)) => problems(&conf, &caddyfile),
        (conf, caddyfile) => conf.err().into_iter().chain(caddyfile.err()).collect(),
    }
}

/// Every line that is not `[Service]`, a comment or a public setting; and a URL on a host Caddy has no site for.
pub(super) fn problems(conf: &str, caddyfile: &str) -> Vec<String> {
    let lines = (1..).zip(conf.lines().map(str::trim));
    lines
        .filter(|(_, line)| !(line.is_empty() || line.starts_with('#') || *line == "[Service]"))
        .filter_map(|(at, line)| {
            let set = line.strip_prefix("Environment=").and_then(|set| set.split_once('='));
            let why = match set.filter(|(name, _)| PUBLIC.contains(name)) {
                None => "only a public setting named in xtask/src/deploy_scripts_settings.rs may stand here: a secret goes \
                         in /etc/weft/control-plane.env on the server",
                Some((_, url)) if !caddyfile.lines().any(|site| site.trim() == format!("{url} {{")) => {
                    "Caddy has no site by that address (.github/deploy/Caddyfile): a client told of it reaches nothing"
                }
                Some(_) => return None,
            };
            Some(format!("{CONF}:{at}: {why}"))
        })
        .collect()
}
