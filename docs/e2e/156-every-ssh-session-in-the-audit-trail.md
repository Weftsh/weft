# 156. Every SSH session in the audit trail

Every session Weft opens on a server is in the team's activity log, under whoever asked, as it begins (before anything
is sent) and as it ends, with what it was for and never what was handed over (decision 0016). With flow 53's sshd and
user, and the stack given a release (`WEFT_RELEASES_URL`):

```sh
weft servers connect 127.0.0.1 --port 2223 --user wefttest --keep-key   # or Weft gives the key up (decision 0251)
weft servers install <id> --password < password-file   # the password piped in, never on the command line
weft servers rotate-key <id>; weft servers revoke-key <id>
weft servers rotate-key <id>                             # with no key held: prints a command, opens no session
# with sshd stopped: rotate-key (exit 7); then, sshd back, the key added by hand: weft servers remove <id>
weft activity; weft servers diagnose <id>
```

Read each began and ended line, who and why, then grep every output, sshd's log, the control plane's log and the
activity table for the password and the agent token in the server's `agent.env`: neither is anywhere. In the dashboard,
install a second server with "Use a password instead" and read the Team page's Activity tab and Diagnose's file.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: Every SSH session in the audit trail (decision 0016): on `up.sh`'s stack on this build, given flow 40's release (`WEFT_RELEASES_URL=http://127.0.0.1:4799`), a real sshd on 127.0.0.1:2223 that took passwords and let in one throwaway user, `wefttest`, with sudo (`tools/e2e/systemctl` first on its path). `weft servers connect`, then `install --password` with a password piped in (10.6 s): `weft activity` listed three sessions, each as it began and as it ended, under "the operator's token": "began an SSH session on srv_06wvm35ex9a8jnt8 to add the key ssh-ed25519 …vwo/sEJQ2I weft@srv_06wvm35ex9a8jnt8 to wefttest's authorized_keys, as wefttest@127.0.0.1:2223 with a one-time password" (why "while installing Weft"), "to read what the server runs" and "to run Weft's install script through sudo", each ended "it exited 0". `rotate-key` (0.38 s) added three (add the new key, check that it signs in, take the old one out, the keys told apart by their ends), `revoke-key` (0.15 s) one, `rotate-key` with no key held none (it printed the command, run by hand), `rotate-key` with sshd stopped (exit 7) one that ended "could not reach the server over SSH: 127.0.0.1:2223: Connection refused (os error 111)", and `remove` (9.5 s) two, "to take Weft off the server" and the key, "while removing the server": 16 sessions' entries in Postgres before the removal. `weft servers diagnose` listed them all. The password and the agent token the install script handed over (103 characters, read back from the server's `agent.env`) were in none of `weft activity --json`, the diagnosis, every command's output, sshd's log, the control plane's log or the activity table. In Chrome as octocat: connected and installed a second server with "Use a password instead" (the field empty as it was sent, the page never holding the password): the Activity tab read "octocat began an SSH session ... with a one-time password" with "while installing Weft" under it, the refused rotation's end with its "not done" badge; Diagnose saved a file holding the six entries; no sideways scroll at 1280 or 390 px and no page error. Both servers removed, Weft taken off this machine, the user and sshd gone
- Result: Pass
