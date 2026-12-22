//! The part of the install script that sets up the runtime service (decision 0132): root's, it makes the containers
//! the agent asks it for, so that an agent that is not root has its apps held to their limits and snapshotted with
//! CRIU. It runs a copy of the release's agent program that is root's, never the weft user's releases, which that
//! user could change; and it answers on a socket only the agent's user may open, in a folder systemd makes for it.

/// Written after the agent's unit, with the release unpacked in `$tmp`; `{version}` is the release's, and `{releases}`
/// where Weft's releases are.
pub(crate) const RUNTIME: &str = r#"runtime_programs=/usr/local/lib/weft/runtime
# runtime copy: begin
# The runtime service's own copy of the agent's program, root's: it only ever moves forward, so the copies of the
# releases before this one go.
install -d -m 0755 "$runtime_programs"
rm -rf "$runtime_programs/.{version}.partial"
install -d -m 0755 "$runtime_programs/.{version}.partial"
install -m 0755 "$tmp/weft-agent" "$runtime_programs/.{version}.partial/"
# Put in place whole over one already here, which may be `current`: there is always one to start.
install -d -m 0755 "$runtime_programs/{version}"
mv -f "$runtime_programs/.{version}.partial/weft-agent" "$runtime_programs/{version}/"
ln -sfn "{version}" "$runtime_programs/.current.new"
mv -Tf "$runtime_programs/.current.new" "$runtime_programs/current"
find "$runtime_programs" -mindepth 1 -maxdepth 1 ! -name "{version}" ! -name current -exec rm -rf {} +
# runtime copy: end
cat > /etc/systemd/system/weft-runtime.service <<'WEFT_UNIT'
[Unit]
Description=Weft runtime: makes the containers this server's agent runs its apps in, as root
# Never given up on: the agent's apps cannot start without it.
StartLimitIntervalSec=0

[Service]
Environment=WEFT_DATA_DIR=/var/lib/weft
Environment=WEFT_RUNTIME_HOME=/var/lib/weft-runtime
Environment=WEFT_RUNTIME_SOCKET=/run/weft-runtime/socket
# Where the service fetches each release the agent moves to, itself, checked against Weft's key.
Environment=WEFT_RELEASES={releases}
ExecStart=/usr/local/lib/weft/runtime/current/weft-agent runtime
# The socket's folder, which the agent's user must reach; the socket itself is that user's alone.
RuntimeDirectory=weft-runtime
RuntimeDirectoryMode=0755
RuntimeDirectoryPreserve=restart
# Its containers, the builds it mounted for them and their snapshots: root's alone.
StateDirectory=weft-runtime
StateDirectoryMode=0700
# Stopping or restarting the service leaves the apps it started serving, as the agent's restarts do (decision 0034).
KillMode=process
# Same open-file ceiling the agent and its build containers use (decision 0204).
LimitNOFILE=65536
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
WEFT_UNIT
"#;
