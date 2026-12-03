//! The script that installs Weft on a connected server (decision 0016), as text, so what it does is tested
//! and the same for every server. It runs as root, on Ubuntu or Debian, and it is fed on standard input:
//! the agent's token is inside it, never on a command line where `ps` would show it. Its body is one function,
//! called with standard input closed, so bash has read all of it before any of it runs, and nothing it runs
//! (apt, dpkg) can swallow the rest of it.

use weft_domain::ServerId;

/// What a server's install needs to know.
#[derive(Debug, Clone, Copy)]
pub struct InstallSettings<'a> {
    pub server: &'a ServerId,
    /// Where the agent calls: the control plane's public address.
    pub control_plane: &'a str,
    pub agent_token: &'a str,
    /// Where releases are downloaded from: `<releases>/v<version>/weft-<version>-<target>.tar.gz`.
    pub releases: &'a str,
    pub version: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0} has characters the install script cannot carry: letters, digits and :/._-~+ only")]
pub struct UnsafeSetting(&'static str);

/// Whether `value` can sit in the script as it is: no spaces, quotes, newlines or shell syntax.
fn plain(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || ":/._-~+".contains(c))
}

const SCRIPT: &str = r#"#!/bin/bash
# Installs Weft's agent and router on this server (decision 0016). Runs as root, on Ubuntu or Debian.
set -euo pipefail
install_weft() {
case "$(uname -m)" in
  x86_64|amd64) target=x86_64-unknown-linux-musl ;;
  aarch64|arm64) target=aarch64-unknown-linux-musl ;;
  *) echo "Weft runs on x86-64 and arm64 servers, not $(uname -m)" >&2; exit 1 ;;
esac
if [ "$(id -u)" -ne 0 ]; then echo "run this as root, or with sudo" >&2; exit 1; fi
command -v systemctl >/dev/null || { echo "Weft runs as systemd services, and systemd is not here" >&2; exit 1; }
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
# runc: each app runs in a container of its own (decision 0047).
apt-get install -y -qq ca-certificates curl git runc >/dev/null
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL "{releases}/v{version}/weft-{version}-$target.tar.gz" -o "$tmp/weft.tar.gz"
tar -xzf "$tmp/weft.tar.gz" -C "$tmp"
install -m 0755 "$tmp/weft-agent" "$tmp/weft-router" /usr/local/bin/
id weft >/dev/null 2>&1 || useradd --system --home-dir /var/lib/weft --shell /usr/sbin/nologin weft
install -d -o weft -g weft -m 0750 /var/lib/weft
install -d -o root -g weft -m 0750 /etc/weft
umask 077
cat > /etc/weft/agent.env <<'WEFT_SETTINGS'
WEFT_CONTROL_PLANE={control_plane}
WEFT_SERVER_ID={server}
WEFT_AGENT_TOKEN={agent_token}
WEFT_DATA_DIR=/var/lib/weft
WEFT_ROUTER_URL=http://127.0.0.1:80
WEFT_SETTINGS
chown root:weft /etc/weft/agent.env
chmod 0640 /etc/weft/agent.env
umask 022
cat > /etc/systemd/system/weft-agent.service <<'WEFT_UNIT'
[Unit]
Description=Weft agent: builds and runs this server's apps
After=network-online.target
Wants=network-online.target

[Service]
User=weft
EnvironmentFile=/etc/weft/agent.env
ExecStart=/usr/local/bin/weft-agent
# Stopping or restarting the agent signals the agent alone: the apps it runs keep serving, and the next agent
# takes them over (decision 0034). systemd's default would kill every process the agent started.
KillMode=process
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
WEFT_UNIT
cat > /etc/systemd/system/weft-router.service <<'WEFT_UNIT'
[Unit]
Description=Weft router: serves this server's apps
After=network-online.target
Wants=network-online.target

[Service]
User=weft
Environment=WEFT_DATA_DIR=/var/lib/weft WEFT_ROUTER_LISTEN=0.0.0.0:80 WEFT_ROUTER_TLS_LISTEN=0.0.0.0:443
AmbientCapabilities=CAP_NET_BIND_SERVICE
ExecStart=/usr/local/bin/weft-router
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
WEFT_UNIT
systemctl daemon-reload
systemctl enable --now weft-agent weft-router
echo "Weft is installed: this server's agent calls {control_plane} as {server}"
}
install_weft </dev/null
"#;

/// The install script for one server, or which setting it could not carry safely.
pub fn install_script(settings: &InstallSettings<'_>) -> Result<String, UnsafeSetting> {
    for (name, value) in [
        ("the control plane's address", settings.control_plane),
        ("WEFT_AGENT_TOKEN", settings.agent_token),
        ("the releases address", settings.releases),
        ("the release version", settings.version),
    ] {
        if !plain(value) {
            return Err(UnsafeSetting(name));
        }
    }
    Ok(SCRIPT
        .replace("{releases}", settings.releases.trim_end_matches('/'))
        .replace("{version}", settings.version)
        .replace("{control_plane}", settings.control_plane.trim_end_matches('/'))
        .replace("{server}", settings.server.as_str())
        .replace("{agent_token}", settings.agent_token))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings<'a>(server: &'a ServerId, token: &'a str) -> InstallSettings<'a> {
        InstallSettings {
            server,
            control_plane: "https://cp.example.com/",
            agent_token: token,
            releases: "https://github.com/weftsh/weft/releases/download",
            version: "0.1.0",
        }
    }

    #[test]
    fn installs_the_release_for_the_servers_processor_and_starts_both_services() {
        let server = ServerId::parse("srv_abc").unwrap();
        let script = install_script(&settings(&server, "a-token-of-at-least-thirty-two-chars")).unwrap();
        assert!(
            script.contains(
                "https://github.com/weftsh/weft/releases/download/v0.1.0/weft-0.1.0-$target.tar.gz"
            )
        );
        assert!(script.contains("WEFT_CONTROL_PLANE=https://cp.example.com\n"));
        assert!(script.contains("WEFT_SERVER_ID=srv_abc\n"));
        assert!(script.contains("chmod 0640 /etc/weft/agent.env"));
        assert!(
            script.contains("apt-get install -y -qq ca-certificates curl git runc"),
            "apps run in containers"
        );
        assert!(script.contains("AmbientCapabilities=CAP_NET_BIND_SERVICE"));
        assert!(
            script.contains("WEFT_ROUTER_TLS_LISTEN=0.0.0.0:443"),
            "HTTPS, with certificates issued here"
        );
        assert!(script.contains("systemctl enable --now weft-agent weft-router"));
        // Restarting the agent (an upgrade) signals it alone, so the apps it runs keep serving.
        let agent_unit = script.split("weft-agent.service").nth(1).unwrap_or_default();
        let agent_unit = agent_unit.split("WEFT_UNIT").nth(1).unwrap_or_default();
        assert!(agent_unit.contains("KillMode=process"), "{agent_unit}");
        for placeholder in ["{releases}", "{version}", "{control_plane}", "{server}", "{agent_token}"] {
            assert!(!script.contains(placeholder), "{placeholder} is left in");
        }
    }

    #[test]
    fn carries_secrets_inside_the_script_never_as_arguments() {
        let server = ServerId::parse("srv_abc").unwrap();
        let script = install_script(&settings(&server, "a-token-of-at-least-thirty-two-chars")).unwrap();
        let line = script.lines().find(|l| l.contains("a-token-of-at-least")).unwrap();
        assert_eq!(
            line, "WEFT_AGENT_TOKEN=a-token-of-at-least-thirty-two-chars",
            "only inside the quoted heredoc"
        );
    }

    #[test]
    fn is_read_whole_before_any_of_it_runs() {
        let server = ServerId::parse("srv_abc").unwrap();
        let script = install_script(&settings(&server, "a-token-of-at-least-thirty-two-chars")).unwrap();
        let lines: Vec<&str> = script.lines().collect();
        let opens = lines.iter().position(|l| *l == "install_weft() {").unwrap();
        assert!(lines[..opens].iter().all(|l| l.starts_with('#') || l.starts_with("set ")), "{script}");
        assert_eq!(lines[lines.len() - 2..], ["}", "install_weft </dev/null"]);
    }

    #[test]
    fn refuses_a_setting_that_could_break_out_of_the_script() {
        let server = ServerId::parse("srv_abc").unwrap();
        for token in ["x\nrm -rf /", "x WEFT_SETTINGS", "$(reboot)", "'quoted'"] {
            assert!(install_script(&settings(&server, token)).is_err(), "{token:?}");
        }
    }
}
