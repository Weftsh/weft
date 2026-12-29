# 2034: Root turns SSH passwords off with one command, once a key has signed in

Date: 2026-12-29. Status: accepted. Adds to 0108.

## Question

A server Weft made takes SSH by key alone from its first boot (0108). A server its owner connected is left as they keep it,
because a mistake there locks them out. How does that owner get the same, and what has to be true before Weft does it?

## Decision

**Root on the server runs `sudo weft-ssh-keys-only on`** (`off`, `status`). Nothing else can: no operation of the API, the
CLI, MCP or the dashboard reaches it, and Weft never does it unasked. The runtime service, which is root and moves to each
release by itself, writes the command as it starts. It runs root's own copy of the
program, never the agent's, which the `weft` user can change.

**It needs proof first: in the last seven days, somebody who administers the server signed in by a key that still lets them
in.** A line in `authorized_keys` alone proves nothing: its private half may be lost, or a rule such as `AllowUsers` in its way.

- **Who**: root, while sshd lets it in by a key (`PermitRootLogin`), or a user in the group `sudo`; not with the shell
  `nologin` or `false`.
- **The sign-in** is read from the journal, from lines the journal itself marks as sshd's (`_COMM` `sshd` or `sshd-session`)
  and root's (`_UID` 0): any user can write a line that reads the same. No journal is no proof.
- **The key** is still in the file sshd reads for that user (`AuthorizedKeysFile`). These do not count:
  - **Weft's own**, known by its comment, `weft@` and the server. Weft signs in with it to install and gives it up a minute
    later (0251). An owner's key so named is taken for one: a refusal too many is no harm.
  - one whose line names a command: cloud images leave the owner's key at root so, only to say "log in as ubuntu";
  - one whose line has an end date, and a certificate;
  - one whose line sshd passes over: commented out, or with an option it does not know. Only options that Weft knows to
    leave a shell count (`restrict`, `pty` and such, `from=`, `environment=`).
- **A key has to do by itself**: where sshd takes none, or asks for a code after it, the command refuses.

**The setting is a file of its own**, `/etc/ssh/sshd_config.d/00-weft-keys-only.conf`: no passwords, no
keyboard-interactive, no empty passwords. It has **no `PermitRootLogin`**: with the rest off root signs in by key alone
anyway, and sshd keeps the first value it reads, so ours would let root in where the owner's own file says `no`. Forwarding,
tries and all else stay the owner's, unlike on a server Weft made.

**sshd has the last word.** `sshd -t` before the reload, `sshd -T` after it. Where either says no, or sshd cannot be told, the
file is taken away again, sshd reads its settings once more if it had read them, and the command says which lines turn passwords
on. For whom a `Match` turns them on, `sshd -T` does not say: those lines are named, and the setting stays.

**`off` removes that file and nothing else, and only while it is as Weft wrote it.** `weft-uninstall` removes the command and
leaves the file, as 0108 leaves the SSH settings of a server Weft made, and says how to remove it.

## Not chosen

- **`--force`**: whoever is sure can write the three lines by hand. A flag serves those who are not.
- **Turning them off for a time, and on again unless somebody confirms**: it needs something that lasts to turn them on
  again. An open connection stays open through a reload, and the command says to keep it.

## Consequences

- `weft servers install --password` does not work on a server while this is on. `weft servers rotate-key` makes a key to add.
- A server that keeps its journal in memory knows only the sign-ins since it started: sign in once more, and run it again.
- Seven days is not for ever: `AllowUsers`, changed after the sign-in that proved the key, is not seen.
  Nor is an account's end (`chage -E`), nor that its owner left an address in `from=`.
