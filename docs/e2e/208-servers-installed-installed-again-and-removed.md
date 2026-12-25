# 208. Servers installed, installed again and removed after Weft gave up its key

Weft forgets its SSH key to a server, and takes its line off it, once the server's agent has called in after the install
(decision 0251). The release is one of `tools/walk/releases.sh <tree> <out>`, which also builds the tree's programs; to have
the control plane check its signature, build that with `WEFT_RELEASE_PUBLIC_KEY=$(cat <out>/weft.pub)`. As root:

```sh
python3 -m http.server 4799 --bind 127.0.0.1 --directory <out>/www &
tools/e2e/down.sh --wipe; tools/e2e/repos.sh
WEFT_E2E_SRV_A=0 WEFT_RELEASES_URL=http://127.0.0.1:4799 WEFT_RELEASE_VERSION=0.2.0 tools/e2e/up.sh; . tools/e2e/env.sh
# The control plane stopped, and started again in $E with the environment it had (/proc/<pid>/environ) but for
# WEFT_AGENT_TOKEN: each agent then calls with its server's own key. The same, between an install and a turn, is the restart.
useradd -m -s /bin/bash wefttest          # their own public key in ~/.ssh/authorized_keys, and in /etc/sudoers.d/wefttest:
#   wefttest ALL=(ALL) NOPASSWD:ALL
#   Defaults:wefttest secure_path=<checkout>/tools/e2e:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
mkdir -p /run/sshd /run/systemd/system    # an sshd on 127.0.0.1:2223, by key alone; the install looks for the second
```

Where `/dev/net/tun` is root's alone (`ls -l`), start sshd under `unshare --mount --propagation private` with a node of mode
0666 bound over it, as `tools/walk/machine.sh` does. Without that the runtime service cannot start, and the agent waits 90 s
for it before its first call. Then, with `authorized_keys` read before and after each step:

```sh
$W servers connect 127.0.0.1 --port 2223 --user wefttest    # run the command it prints, which adds Weft's line
$W servers install <id>                                     # the line goes within about a minute; the user's own stays
$W projects create given --repo acme/site; $W deploy given --folder <a folder with an index.html>   # no key held: it serves
$W servers install <id>                                     # exit 6: "holds no SSH key ...: `weft servers rotate-key <id>`"
$W servers rotate-key <id>                                  # prints the command that adds the new key: run it, wait a turn
$W servers install <id>                                     # the key is still there, the install works, the key goes again
$W projects delete given; $W servers remove <id>            # "run `sudo weft-uninstall` on it": run it over ssh as wefttest
$W servers install-script <id> | ssh -p 2223 wefttest@127.0.0.1 sudo bash       # another server, by the script: it goes too
$W servers connect ... --keep-key; $W servers install <id>  # the line stays, and the list says "and keeps it"
$W servers install <id> --keep-key                          # the same for one connected without it
# the release's server stopped: install exits 7 and the line stays; started again, install works and the line goes
# sshd stopped right after an install: the list says "no SSH key", and `weft activity` names the line to remove
$W servers list; $W activity
```

Weft looks every 30 s, so a line that is to stay is looked for after 33 s or more. After each, the dashboard's Servers page
and the Team page's Activity tab, signed in as a member, at 1280 and 375 pixels. At the end `weft-uninstall`, then the user,
the sudoers file, the sshd and `/run/systemd/system` go.

Last run 24 December 2026: see below.

## Last run

- Date: 2026-12-24
- Flow: Servers installed, installed again and removed after Weft gave up its SSH key (decision 0251): `tools/e2e/up.sh` on Postgres with no srv_a, its control plane given a signed release and no operator agent token, a real sshd on 127.0.0.1:2223 and a user, `wefttest`, with a key of their own. Installed over SSH and by the script, Weft's line was gone within 25 s of the agent's first call, the user's own as it was, the agent online, and a folder deployed with no key held answered 200. With `--keep-key`, at the connect and at the install, the line was there 33 s and more after the agent called. After an install that failed (no release to fetch, exit 7) the line stayed, also where the server's earlier agent went on calling, and the next install needed nothing new. With no key, `install` exited 6 and named `rotate-key`; the new key was still there 35 s later, the install worked, and the key went again. `remove` named `sudo weft-uninstall`, which took Weft off but for four small settings files. The control plane stopped between the install and the turn: the key went 1 s after its start. sshd stopped: the key was forgotten, and `weft activity` named the line. The Servers and activity pages after each at 1280 and 375 px: right, no sideways scroll
- Result: Pass; two small faults are issues of their own
