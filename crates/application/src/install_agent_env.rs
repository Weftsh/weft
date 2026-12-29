//! The part of the install script that writes the agent's settings, afresh each time but for two that nothing on the
//! server can tell: where the internet reaches it, behind NAT (decision 0050), and the root certificates of the proxy it
//! is behind (`SSL_CERT_FILE`, decision 0069). Its operator says each once, and every later install keeps it, as it keeps
//! the router's ports.

/// Run with `umask 077`, `$http_port` the router's; `{control_plane}`, `{server}` and `{agent_token}` are settings.
pub(crate) const AGENT_ENV: &str = r#"# agent settings: begin
# Where the internet reaches this server, as this install was told (WEFT_PUBLIC_ADDRESS), or else as the settings say
# that an earlier install or its operator left; nothing where neither does, and its agent finds it.
public_address() {
  if [ -n "${WEFT_PUBLIC_ADDRESS:-}" ]; then
    echo "WEFT_PUBLIC_ADDRESS=$WEFT_PUBLIC_ADDRESS"
  elif [ -f "$1" ]; then
    sed -n '/^WEFT_PUBLIC_ADDRESS=./p' "$1" | tail -n 1
  fi
}
reached_at="$(public_address /etc/weft/agent.env)"
# The root certificates the settings name, as their operator left them: behind a proxy that shows a certificate of its
# own, the server takes no release without them. The last line counts, as it does for systemd.
root_certificates() {
  if [ -f "$1" ]; then
    sed -n '/^SSL_CERT_FILE=/p' "$1" | tail -n 1 | sed '/^SSL_CERT_FILE=$/d'
  fi
}
trusts="$(root_certificates /etc/weft/agent.env)"
cat > /etc/weft/agent.env <<'WEFT_SETTINGS'
WEFT_CONTROL_PLANE={control_plane}
WEFT_SERVER_ID={server}
WEFT_AGENT_TOKEN={agent_token}
WEFT_DATA_DIR=/var/lib/weft
WEFT_RUNTIME_SOCKET=/run/weft-runtime/socket
WEFT_SETTINGS
echo "WEFT_ROUTER_URL=http://127.0.0.1:$http_port" >> /etc/weft/agent.env
[ -z "$reached_at" ] || echo "$reached_at" >> /etc/weft/agent.env
[ -z "$trusts" ] || printf '%s\n' "$trusts" >> /etc/weft/agent.env
chown root:weft /etc/weft/agent.env
chmod 0640 /etc/weft/agent.env
# agent settings: end
"#;

#[cfg(test)]
#[path = "install_agent_env_tests.rs"]
mod tests;
