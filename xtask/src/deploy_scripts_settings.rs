//! What the deploy tells the hosted control plane (`.github/deploy/control-plane.public.env`, read by its unit last):
//! public settings alone, each named here, no name a client connects to that Caddy does not serve, no release for the
//! servers that the changelog does not have, and no value for its log lines that it would refuse to start with.

use std::path::Path;

use crate::changelog;

pub(super) const CONF: &str = ".github/deploy/control-plane.public.env";
const CADDYFILE: &str = ".github/deploy/Caddyfile";

/// The addresses that may stand in a public repository. A secret is set on the server, in
/// `/etc/weft/control-plane.env`.
const ADDRESSES: &[&str] = &["WEFT_MCP_URL"];
/// The release the servers run, which may stand there too (decision 0245).
const RELEASE: &str = "WEFT_RELEASE_VERSION";
/// Whether the control plane's own log lines go to PostHog, and from which level (decision 0262).
const LOGS: &str = "WEFT_POSTHOG_LOGS";
const LOGS_LEVEL: &str = "WEFT_POSTHOG_LOGS_LEVEL";

pub(super) fn shape(root: &Path) -> Vec<String> {
    let read =
        |rel: &str| std::fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel} cannot be read: {e}"));
    match (read(CONF), read(CADDYFILE), read(changelog::FILE)) {
        (Ok(conf), Ok(caddyfile), Ok(changelog)) => problems(&conf, &caddyfile, &changelog),
        (conf, caddyfile, changelog) => {
            [conf, caddyfile, changelog].into_iter().filter_map(Result::err).collect()
        }
    }
}

/// Every line that is not a comment or a public setting; a URL on a host Caddy has no site for; a release without a
/// section of its own in the changelog; and a value for the log lines that the control plane does not know.
pub(super) fn problems(conf: &str, caddyfile: &str, changelog: &str) -> Vec<String> {
    let lines = (1..).zip(conf.lines().map(str::trim));
    lines
        .filter(|(_, line)| !(line.is_empty() || line.starts_with('#')))
        .filter_map(|(at, line)| {
            let why = match line.split_once('=') {
                Some((RELEASE, version)) if changelog::releases(changelog).any(|known| known == version) => {
                    return None;
                }
                Some((RELEASE, _)) => {
                    "WEFT_RELEASE_VERSION has to be a version with its own section in CHANGELOG.md (`## <version> \
                     (<date>)`), written as it is there: every server is moved to the release this line names"
                }
                Some((name, url)) if ADDRESSES.contains(&name) => {
                    if caddyfile.lines().any(|site| site.trim() == format!("{url} {{")) {
                        return None;
                    }
                    "Caddy has no site by that address (.github/deploy/Caddyfile): a client told of it reaches nothing"
                }
                Some((LOGS, "0" | "1") | (LOGS_LEVEL, "error" | "warn" | "info")) => return None,
                Some((LOGS, _)) => {
                    "WEFT_POSTHOG_LOGS has to be 1 or 0, with nothing after it: the control plane starts with no other"
                }
                Some((LOGS_LEVEL, _)) => {
                    "WEFT_POSTHOG_LOGS_LEVEL has to be error, warn or info, with nothing after it: the control plane \
                     starts with no other"
                }
                _ => {
                    "only a public setting named in xtask/src/deploy_scripts_settings.rs may stand here: a secret goes \
                     in /etc/weft/control-plane.env on the server"
                }
            };
            Some(format!("{CONF}:{at}: {why}"))
        })
        .collect()
}
