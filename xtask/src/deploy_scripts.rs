//! Static syntax checks for the production deploy scripts under `.github/deploy/`, and that install /
//! deploy pack, validate, reload and roll back the weft-sh Caddyfile, and heal/verify `/etc/weft`.
//! Also runs the shared helpers under `tools/lib/` (`tools_lib`): `bash -n` and every `*_test.sh`
//! (decision 0208), so those smoke tests cannot sit green while broken.

use std::path::Path;
use std::process::Command;

#[path = "deploy_scripts_settings.rs"]
mod settings;

#[path = "deploy_scripts_names.rs"]
mod names;

/// Where the deploy scripts live.
pub(crate) const DIR: &str = ".github/deploy";
const INSTALL: &str = ".github/deploy/install.sh";
const ETC_WEFT: &str = ".github/deploy/etc-weft.sh";
const FRONT_DOOR: &str = ".github/deploy/front-door.sh";
const DEPLOY_YML: &str = ".github/workflows/deploy.yml";

/// What install.sh must do with an optional packed Caddyfile, and heal/verify `/etc/weft` before restart (0205).
const INSTALL_NEEDLES: &[&str] = &[
    "WEFT_DEPLOY_CADDYFILE",
    "WEFT_DEPLOY_CADDY_BIN",
    "validate --config",
    "--adapter caddyfile",
    "reload caddy",
    "keep/Caddyfile",
    "keep/control-plane.public.env",
    "keep/deployed",
    "heal_etc_weft",
    "verify_etc_weft",
    "etc-weft.sh",
    "WEFT_DEPLOY_ETC_WEFT",
    "front-door.sh\" in \"$new/nginx\"",
    "bash \"$keep/front-door.sh\" back",
];

/// The front door's files are tested before nginx takes them, and what nginx says is not for the public log (0269).
const FRONT_DOOR_NEEDLES: &[&str] = &[
    "/etc/nginx/weft",
    "\"$nginx_bin\" -T 2>&1",
    "privately \"$nginx_bin\" -t && reloading=1 && reload_nginx",
    "privately \"$systemctl_bin\" reload nginx",
    "\"$@\" >> \"$log\" 2>&1",
    "umask 077",
];

/// Shared heal/verify for the whole `/etc/weft` control-plane tree (decision 0205).
const ETC_WEFT_NEEDLES: &[&str] = &[
    "control_plane_group",
    "chown -R root:weft",
    "find \"$etc\" -type d -exec chmod 0750",
    "find \"$etc\" -type f -exec chmod o-rwx",
    "stat -c '%U'",
    "stat -c '%G'",
    "stat -c '%a'",
    "world-readable",
    "ownership or mode drifted",
    "want root:weft 750",
];

/// What deploy.yml must do so production actually receives and can roll back the Caddyfile, and fail-loud
/// verify the whole `/etc/weft` tree after deploy (decision 0205).
const DEPLOY_NEEDLES: &[&str] = &[
    "cp .github/deploy/Caddyfile dist/Caddyfile",
    "cp -r .github/deploy/nginx dist/nginx",
    "deploy.tgz.sha256 .github/deploy/*.sh",
    "bash \"$keep/front-door.sh\" back",
    "cp .github/deploy/control-plane.public.env dist/control-plane.public.env",
    "keep/Caddyfile",
    "keep/deployed",
    "reload caddy",
    "etc-weft.sh",
    "bash .github/deploy/find-build.sh",
    "bash .github/deploy/not-older.sh",
    "bash .github/deploy/release-published.sh .github/deploy/control-plane.public.env",
    "bash /var/lib/weft-deploy/etc-weft.sh verify",
    "bash /var/lib/weft-deploy/etc-weft.sh heal",
    "Verify /etc/weft ownership and mode",
    "steps.etc_weft.outcome",
];

/// verify-live.sh must assert the referral short-link redirect (HTTP 302 + Location), not only page 200s, and that an MCP
/// client can sign in at the name it is told to connect to (decision 0213), and asks for every name the front door has.
const VERIFY_LIVE: &str = ".github/deploy/verify-live.sh";
const VERIFY_NEEDLES: &[&str] = &[
    "check_mcp_sign_in \"$MCP_URL\"",
    "check_front_door \"$SCRIPT_DIR/nginx/https-names.map\"",
    "check_referral_redirect",
    "code=smoke-check",
    "/r/${code}",
    "expected 302",
    "/?ref=${code}",
    "--max-redirs 0",
];

/// Runs `bash -n` on every `.sh` script in `.github/deploy/` so syntax errors fail the static checks,
/// holds install.sh / deploy.yml / etc-weft.sh to packing, validating, reloading, healing and verifying,
/// and runs the `tools/lib/` helpers' syntax and `*_test.sh` smoke checks (decision 0208).
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = of_the_deploy(root);
    problems.extend(crate::tools_lib::shape(root));
    problems
}

/// `shape` without the script tests, which take most of its time: the tests of `tools_lib` run those.
fn of_the_deploy(root: &Path) -> Vec<String> {
    let mut problems = bash_syntax(root);
    problems.extend(file_has(root, INSTALL, INSTALL_NEEDLES));
    problems.extend(file_has(root, ETC_WEFT, ETC_WEFT_NEEDLES));
    problems.extend(file_has(root, FRONT_DOOR, FRONT_DOOR_NEEDLES));
    problems.extend(file_has(root, DEPLOY_YML, DEPLOY_NEEDLES));
    problems.extend(file_has(root, VERIFY_LIVE, VERIFY_NEEDLES));
    problems.extend(settings::shape(root));
    problems.extend(names::shape(root));
    problems
        .extend(std::fs::read_to_string(root.join(VERIFY_LIVE)).iter().flat_map(|text| asked_by_hand(text)));
    for rel in [DEPLOY_YML, INSTALL, ETC_WEFT, FRONT_DOOR, VERIFY_LIVE] {
        problems
            .extend(std::fs::read_to_string(root.join(rel)).iter().flat_map(|text| staged_in_tmp(rel, text)));
    }
    problems
}

fn bash_syntax(root: &Path) -> Vec<String> {
    let dir = root.join(DIR);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) => return vec![format!("{DIR} cannot be read: {error}")],
    };
    let mut scripts = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("sh") {
            scripts.push(path);
        }
    }
    scripts.sort();
    let mut problems = Vec::new();
    for script in scripts {
        let rel = script.strip_prefix(root).unwrap_or(&script).display();
        match Command::new("bash").arg("-n").arg(&script).output() {
            Ok(output) if output.status.success() => {}
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                problems.push(format!("{rel}: bash -n failed: {stderr}"));
            }
            Err(error) => problems.push(format!("{rel}: could not run bash -n: {error}")),
        }
    }
    problems
}

/// Every line that names a file in `/tmp`. What the deploy runs, it runs as root on weft-sh, where anyone may make a
/// folder in /tmp by a name they can guess and put their own script in it first (decision 0215).
fn staged_in_tmp(rel: &str, text: &str) -> Vec<String> {
    (1..)
        .zip(text.lines())
        .filter(|(_, line)| !line.trim_start().starts_with('#') && line.contains("/tmp/"))
        .map(|(at, _)| {
            format!(
                "{rel}:{at}: names a file in /tmp, which anyone on the server can make first: use a folder only root \
                 writes (/var/lib/weft-deploy), `mktemp -d`, or $RUNNER_TEMP on the runner (decision 0215)"
            )
        })
        .collect()
}

/// Every line of `verify-live.sh` that runs curl outside the two functions that ask again when nothing answers: a deploy
/// was put back for one lost request.
fn asked_by_hand(text: &str) -> Vec<String> {
    let mut within = "";
    let mut found = Vec::new();
    for (at, line) in (1..).zip(text.lines()) {
        within = line.strip_suffix("() {").unwrap_or(if line == "}" { "" } else { within });
        let asks = !line.trim_start().starts_with('#') && line.contains("curl -");
        if asks && !["fetch_200", "status_of"].contains(&within) {
            found.push(format!(
                "{VERIFY_LIVE}:{at}: ask through `status_of` or `fetch_200`: one request lost on its way is no answer, and \
                 what this script calls wrong is put back"
            ));
        }
    }
    found
}

fn file_has(root: &Path, rel: &str, needles: &[&str]) -> Vec<String> {
    let text = match std::fs::read_to_string(root.join(rel)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{rel} cannot be read: {error}")],
    };
    needles
        .iter()
        .filter(|needle| !text.contains(*needle))
        .map(|needle| format!("{rel}: missing `{needle}` (deploy /etc/weft gate)"))
        .collect()
}

#[cfg(test)]
#[path = "deploy_scripts_sandbox.rs"]
mod sandbox;

#[cfg(test)]
#[path = "deploy_scripts_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "deploy_scripts_etc_weft_tests.rs"]
mod etc_weft_tests;

#[cfg(test)]
#[path = "deploy_scripts_settings_tests.rs"]
mod settings_tests;

#[cfg(test)]
#[path = "deploy_scripts_names_tests.rs"]
mod names_tests;

#[cfg(test)]
#[path = "deploy_scripts_live_tests.rs"]
mod live_tests;

#[cfg(test)]
#[path = "deploy_scripts_build_tests.rs"]
mod build_tests;

#[cfg(test)]
#[path = "deploy_scripts_look_tests.rs"]
mod look_tests;

#[cfg(test)]
#[path = "deploy_scripts_secrets_tests.rs"]
mod secrets_tests;

#[cfg(test)]
#[path = "deploy_scripts_caddy_tests.rs"]
mod caddy_tests;

#[cfg(test)]
#[path = "deploy_scripts_front_door_tests.rs"]
mod front_door_tests;
