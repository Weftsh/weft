use super::*;

/// The lines a reinstall ran as root until 21 December 2026, word for word.
const FOLLOWED: &str = r#"install -d -o "$weft_user" -g "$weft_group" -m 0755 "$releases"
rm -rf "$releases/.{version}.partial"
install -d -o "$weft_user" -g "$weft_group" -m 0755 "$releases/.{version}.partial"
install -o "$weft_user" -g "$weft_group" -m 0755 "$tmp/weft-agent" "$tmp/weft-router" "$releases/.{version}.partial/"
rm -rf "$releases/{version}"
mv "$releases/.{version}.partial" "$releases/{version}"
  ln -sfn "$was" "$releases/.previous.new"
  mv -Tf "$releases/.previous.new" "$releases/previous"
ln -sfn "{version}" "$releases/.current.new"
mv -Tf "$releases/.current.new" "$releases/current"
rm -f "$releases/trial" "$releases/went-back"
"#;

#[test]
fn finds_every_line_a_reinstall_once_ran_as_root_below_the_weft_users_folder() {
    let found: Vec<_> = followed_as_root(FOLLOWED).into_iter().map(|(number, _)| number).collect();
    assert_eq!(found, (1..=FOLLOWED.lines().count()).collect::<Vec<_>>());
    for line in [
        "chown -R weft:weft /var/lib/weft/edge",
        "echo hello > /var/lib/weft/edge/addresses",
        "[ -d x ] || mkdir -p \"$root/var/lib/weft/apps\"",
        "rm -rf /var/lib/weft/releases/0.1.0",
        "tar -xzf weft.tar.gz -C /var/lib/weft/releases",
    ] {
        assert_eq!(followed_as_root(line).len(), 1, "{line}");
    }
}

#[test]
fn leaves_alone_what_the_weft_user_does_what_only_reads_and_the_folder_itself() {
    let fine = r#"
# install -d -o weft /var/lib/weft/releases
install -d -o weft -g weft -m 0750 /var/lib/weft
releases=/var/lib/weft/releases
as_weft() { env -i PATH="$PATH" setsid -w runuser -u weft -- bash -s -- "$@"; }
as_weft "$releases" 3<"$tmp/weft-agent" <<'WEFT_RELEASES'
mkdir -p "$releases"
cat <&3 > "$releases/weft-agent"
WEFT_RELEASES
rm -f /var/lib/weft/server-key /var/lib/weft/call-key
rm -rf "$root/var/lib/weft" "$root/var/lib/weft-runtime"
router_moves "$(readlink "$releases/current")" || systemctl restart weft-router
curl -fsSL "$releases/v$version/$file" -o "$tmp/$file" || fail "no $file"
ExecStart=/var/lib/weft/releases/current/weft-agent
"#;
    assert_eq!(followed_as_root(fine), Vec::<(usize, &str)>::new());
    let after = format!("{fine}ln -s x \"$releases/current\"\n");
    assert_eq!(followed_as_root(&after).len(), 1, "a block ends where its tag stands");
}

#[test]
fn reads_the_scripts_that_run_as_root_and_not_their_tests() {
    for file in ["crates/application/src/install.rs", "install/self-host.sh", ".github/deploy/install.sh"] {
        assert!(scripts(file), "{file}");
    }
    for file in ["crates/application/src/install_tests.rs", "bins/agent/src/releases.rs", NOT_ROOT[0]] {
        assert!(!scripts(file), "{file}");
    }
}

#[test]
fn finds_a_whole_tree_given_to_the_group_every_app_runs_in() {
    // As the deploy's heal did it whatever systemd said, and the uninstall before it.
    for line in [
        "    chown -R root:weft \"$etc\" 2>/dev/null || true",
        "chown -R root:weft \"$root/etc/weft\"",
        "if [ -d \"$dir\" ]; then chgrp -hR weft \"$dir\"; fi",
        "chown --recursive weft:weft /srv/keys",
    ] {
        assert_eq!(trees_given_to_weft(line).len(), 1, "{line}");
    }
    let by_name = r#"
# chown -R root:weft /etc/weft, never again
chown root:weft /etc/weft/agent.env
find "$etc" -type d -exec chown root:weft {} +
chown -R "$owner" "$dst.next"
chgrp -R control /etc/control
"#;
    assert_eq!(trees_given_to_weft(by_name), Vec::<(usize, &str)>::new());
}

#[test]
fn finds_a_service_stopped_with_nothing_to_start_it_again_when_the_script_fails() {
    // The install's own lines until 22 December 2026.
    let before = r#"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
systemctl stop weft-agent 2>/dev/null || true
as_weft "$releases" <<'WEFT_RELEASES'
WEFT_RELEASES
systemctl start weft-agent 2>/dev/null || true
"#;
    assert_eq!(
        stopped_for_good(before),
        [(4, "systemctl stop weft-agent 2>/dev/null || true")],
        "the start after it is never reached"
    );
    let now = r#"
agent_back() {
  case "$agent_was" in active) systemctl start weft-agent 2>/dev/null || true ;; esac
}
trap agent_back EXIT
# systemctl stop weft-router would take the apps with it
systemctl stop weft-agent 2>/dev/null || true
systemctl disable --now weft-agent weft-runtime
"#;
    assert_eq!(stopped_for_good(now), Vec::<(usize, &str)>::new());
    assert_eq!(stopped_for_good(&now.replace("start weft-agent", "start weft-router")).len(), 1);
}

#[test]
fn finds_a_file_of_the_servers_emptied_before_it_is_written() {
    // The install's and self-host's own lines until 22 December 2026.
    for line in [
        "cat > /usr/local/lib/weft/agent-trial <<'WEFT_TRIAL'",
        "cat > /etc/weft/router.env <<WEFT_PORTS",
        "cat >> /etc/weft/firewall.nft <<WEFT_LOCKDOWN\\n\\",
        "cat > /etc/systemd/system/weft-agent.service <<'WEFT_UNIT'",
        "{runtime}cat > /etc/systemd/system/weft-router.service <<'WEFT_UNIT'",
        "cat > {SSH_DROP_IN} <<'WEFT_SSH'\\n\\",
        "printf '%s\\n' \"$token\" > /etc/weft/token",
        "    echo \"$server\" > /etc/weft/server",
        "echo \"$unit\" >\"/etc/systemd/system/x.service\"",
    ] {
        assert_eq!(written_in_place(line).len(), 1, "{line}");
    }
    let fine = r#"
# cat > /etc/weft/router.env
whole /etc/weft/router.env <<WEFT_PORTS
cat > /etc/weft/agent.env.new <<'WEFT_SETTINGS'
echo "$reached_at" >> /etc/weft/agent.env.new
if cat > "$writing" && chmod "${2:-0644}" "$writing"; then return 0; fi
grep -q weft /etc/subuid 2>/dev/null || cat /etc/weft/router.env >&2
ExecStart=/usr/sbin/nft -f /etc/weft/firewall.nft
Some(path) => {NAMED}
fn whole() -> {Vec}
"#;
    assert_eq!(written_in_place(fine), Vec::<(usize, &str)>::new());
}
