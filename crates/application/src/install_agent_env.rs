//! The part of the install script that writes the agent's settings, afresh each time but for two that nothing on the
//! server can tell: where the internet reaches it, behind NAT (decision 0050), and the root certificates of the proxy it
//! is behind (`SSL_CERT_FILE`, decision 0069). Its operator says each once, and every later install keeps it, as it keeps
//! the router's ports. What else its operator added is left out, of the router's settings too, and the install says so.

/// Run with `umask 077`, `$http_port` the router's; `{control_plane}`, `{server}` and `{agent_token}` are settings.
/// `say_left_out` serves the router's settings too, which `install.rs` writes after these.
pub(crate) const AGENT_ENV: &str = r#"# settings left out: begin
# The names of the settings in the file $1 that are not empty. Never any of a value, which may be a secret:
# not what looks like a name on a later line of one, as systemd reads them, and not what follows a byte that is no text.
setting_names() {
  [ ! -f "$1" ] || LC_ALL=C sed -n '
    /^[[:space:]]*[#;]/d
    :value
    /\\$/{$!{N;b value;};}
    /^[^=]*=[[:space:]]*"\(\\.\|[^"\\]\)*$/{$!{N;b value;};}
    /^[^=]*=[[:space:]]*\x27[^\x27]*$/{$!{N;b value;};}
    /^[^=]*=[[:space:]]*\(""\|\x27\x27\)\{0,1\}[[:space:]]*$/d
    s/^[[:space:]]*\([A-Za-z_][A-Za-z0-9_]*\)[[:space:]]*=.*/\1/p' "$1"
}
# Says which of the settings $2, those the file $1 had before it was written, are not in it now. weft-$3 reads it.
say_left_out() {
  local name now gone=""
  now=" $(echo $(setting_names "$1")) "
  for name in $2; do
    case "$now$gone " in *" $name "*) ;; *) gone="$gone $name" ;; esac
  done
  [ -z "$gone" ] || echo "left out of $1, which every install writes afresh:$gone. Add again what you still want, then: systemctl restart weft-$3" >&2
}
# settings left out: end
# agent settings: begin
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
had="$(setting_names /etc/weft/agent.env)"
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
say_left_out /etc/weft/agent.env "$had" agent
# agent settings: end
"#;

#[cfg(test)]
#[path = "install_agent_env_tests.rs"]
mod tests;
