# 2034: Root turns SSH passwords off with one command, once a key has signed in

Date: 2026-12-29. Status: accepted. Adds to 0108.

## Question

A server Weft made takes SSH by key alone (0108). One its owner connected is left as they keep it: a mistake there locks them
out. How does that owner get the same, and what has to be true first?

## Decision

**Root on the server runs `sudo weft-ssh-keys-only on`** (`off`, `status`). No operation reaches it, and Weft never does it
unasked. The runtime service, which is root, writes the command as it starts. It runs root's own copy of the program, never
the agent's, which the `weft` user can change.

**It needs proof first: in the last seven days, somebody who administers the server signed in by a key that still lets them
in.** A line in `authorized_keys` alone proves nothing: its private half may be lost.

- **Who**: root, while sshd lets it in by a key, or a user in the group `sudo`; not with the shell `nologin` or `false`.
- **The sign-in** is read from journal lines the journal itself marks as sshd's (`_COMM`) and root's (`_UID` 0): any user can
  write one that reads the same. No journal is no proof.
- **Nothing sshd goes by changed after it**: a file with the user's keys, `/etc/passwd`, `shadow`, `group`, `sshd_config` and
  its drop-ins, by `ctime` (text, owner and mode; nobody can set it back). What changed has let nobody in yet, so sign in once
  more. Weft need not know every way to shut a key out: twice it did not. A refusal too many is no harm.
- **The key** is still in the file sshd reads for that user. These do not count:
  - **Weft's own**, known by its comment, `weft@` and the server: Weft gives it up after the install (0251);
  - a line that names a command (cloud images leave the owner's key at root so), has an end date or is a certificate's;
  - a line sshd passes over: commented out, or with an option Weft does not know to leave a shell;
  - a file sshd passes over (`StrictModes`): others may change it or a folder it is in;
  - a file its user cannot read, or in a folder they cannot enter. The command opens it as that user (`setpriv`), as sshd
    does, so the kernel answers. A folder's own `ctime` is no help: each new file changes it.
- **A key has to do by itself**: where sshd takes none, or asks for a code after it, the command refuses.

**The setting is a file of its own**, `/etc/ssh/sshd_config.d/00-weft-keys-only.conf`, against all ways to ask for a password.
It has **no `PermitRootLogin`**: sshd keeps the first value it reads, so ours would let root in where the owner's says `no`.

**sshd has the last word.** `sshd -t` before the reload, `sshd -T` after it. Where either says no, or sshd cannot be told, the
file is taken away again and the command says which lines turn passwords on. For whom a `Match` turns them on, `sshd -T` does
not say: those lines are named, and the setting stays.

**`off` removes that file alone, and only while it is as Weft wrote it.** `weft-uninstall` leaves it and says how to remove it.

## Not chosen

- **`--force`**: whoever is sure can write the lines by hand.
- **On for a time, and off again unless somebody confirms**: it needs something that lasts to do so. An open connection stays
  open through a reload, and the command says to keep it.

## Consequences

- `weft servers install --password` does not work there. `weft servers rotate-key` makes a key to add.
- A journal kept in memory knows only the sign-ins since the server started.
- Not seen: an account's end (`chage -E`) set before the sign-in and past since; an owner who left an address in `from=`; an
  `AllowUsers` written before the sign-in that sshd was not told of until our reload. Hence the second connection.
