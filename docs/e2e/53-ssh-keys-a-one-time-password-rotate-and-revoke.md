# 53. SSH keys: a one-time password, rotate and revoke

A control plane on :4790 handing out flow 40's release (with `WEFT_SSH_PRIVATE_ADDRESSES=1` since decision 0111),
and a second real sshd on 127.0.0.1:2223 that takes passwords
and lets in one throwaway user, `wefttest`, who has a key of their own in `authorized_keys` and may use sudo (with
`tools/e2e/systemctl` first on sudo's path, as in flow 46). Passwords and keys were made for the run, read from files
and never printed (decision 0070). Since decision 0251 Weft gives the key up within a minute of the agent's first call, so
connect with `--keep-key` to rotate and revoke a key that is held:

```sh
weft servers connect 127.0.0.1 --port 2223 --user wefttest --keep-key
WEFT_SSH_PASSWORD=... weft servers install srv_3m2k93y80vksbavw --password   # no key added by hand
weft servers rotate-key srv_3m2k93y80vksbavw; weft servers revoke-key srv_3m2k93y80vksbavw
weft servers rotate-key srv_3m2k93y80vksbavw   # with no key held: prints the command that adds the new one
# with sshd stopped: rotate-key, then revoke-key; then a wrong password, none, and one on the command line
```

The password install took 3.5 s: sshd logged one password sign-in, then only keys; Weft's line sat beside the user's
own, and the server came online with agent 0.1.0-rc.1. The password was in none of the control plane's log, its
environment, the CLI's output, `weft activity`, `weft servers list` or sshd's log. `rotate-key` took 0.37 s and left one
line of Weft's, a different one, with the user's own untouched. `revoke-key` took it off ("and the key is off the
server"), the list showed "no SSH key" under the server, and the agent stayed online: it dials out over HTTP. Rotating
then made a key and printed `ssh -p 2223 wefttest@127.0.0.1 "mkdir -p ~/.ssh && echo '...' >> ~/.ssh/authorized_keys"`;
run as the owner with their own key, it worked, and the next rotation signed in with it.

With sshd stopped, `rotate-key` exited 7 ("could not reach the server over SSH: 127.0.0.1:2223: Connection refused")
and changed nothing, the key still "held"; `revoke-key` exited 0, forgot the key ("revoked") and named the line to take
off by hand, which was then removed with `sed` as the user. A wrong password on a second server exited 6, "the server
refused the password for wefttest@127.0.0.1", with nothing added and the password in neither the answer nor the log;
nothing piped exited 3, "no SSH password: set WEFT_SSH_PASSWORD, or pipe it in (never on the command line)"; a password
after `--password` was refused as an argument, exit 2.

The same from the dashboard, signed in as octocat, at 1280 px: "Make a new key" (54 ms), its command run by hand,
"Rotate key" (0.8 s, a different line on the server), "Revoke" (0.2 s, no line of Weft's left), "Make a new key" again
and added; on the second server, "Use a password instead" and a wrong password: the field was empty the moment it was
sent, the row said "the server refused the password for wefttest@127.0.0.1", and the page held the password nowhere.
Nothing scrolled sideways at 390 px, and no page error was logged. The row first read "Reached over SSH with a key of
Weft's own" right after "Make a new key", before that key was on the server; it now reads "Weft holds an SSH key of its
own for it". `weft servers remove` then took Weft off over SSH with the key added by hand, `/etc/weft`'s self-host
files checked unchanged against their sums, and the throwaway user, its sudoers file and the sshd went. Removing first left
Weft's own line in `authorized_keys` (harmless, since Weft forgets the private half, but not Weft's to leave): removal
now takes it out, signing in with the key one last time (decision 0063). Run again, `weft servers remove` said "Removed
srv_kv5dtrvmwp3wxw48 and took Weft off it." and left the user's own line alone in `authorized_keys`. Last run 5
December 2026.

Weft gives the key up by itself (decision 0251), on `up.sh`'s stack, with a real sshd on 127.0.0.1:2223 for `wefttest` and
two servers' agents started by hand with their install scripts' keys, as plain processes:

```sh
weft servers connect 127.0.0.1 --port 2223 --user wefttest      # then its line into authorized_keys; again with --keep-key
weft servers install srv_q5fjy0mw29gr1ecs                       # exit 6, "systemd is not running": the key stays
weft servers install-script srv_q5fjy0mw29gr1ecs                # its agent started with the script's WEFT_AGENT_TOKEN
weft servers list; weft activity
```

18 s after the agent started, Weft's line was gone from `authorized_keys` and the user's own was still there; the list said
"no SSH key" with the server online, and the activity log had the SSH session and "weft: gave up its SSH key to srv_…". With
sshd stopped before a second server's agent called, its key went all the same, and the entry said "Connection refused" and
the line to remove. The dashboard's two sentences after an install and the box's description were looked at at 1280 and 375
px, the install's answer played: nothing scrolls sideways. Installs over SSH and by the script that work, installing again
and removing without a key are flow 208. A control plane stopped (`kill -TERM`) while it signed in to a server that took
the connection and never answered left after 4.8 s, `/healthz` still answering meanwhile, and its next start showed the
entry with "Weft was stopped before the server had answered" and the line to remove.
Last run 24 December 2026.

## Last run

- Date: 2026-12-05
- Flow: SSH keys: a server installed with a one-time password and no key added by hand, the password in no log, answer or list; `rotate-key` leaving one new line of Weft's beside the user's own; `revoke-key` taking it off with the agent still online; rotating with no key held printing the command that adds one; with sshd down, rotating refused and revoking forgetting the key and naming the line; a wrong password, none, and one on the command line refused; the same from the dashboard at 1280 and 390 px
- Result: Pass (decision 0070), after two fixes found by looking: the row said Weft reached the server with its key before that key was there, and removing a server left Weft's own line in `authorized_keys`
