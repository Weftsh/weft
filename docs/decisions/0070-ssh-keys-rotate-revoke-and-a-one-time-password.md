# 0070. A server's SSH key is rotated or revoked in one step, and a one-time password stands in for it

Date: 2026-12-05. Status: accepted. Since decision 0251, Weft no longer keeps the key until a person revokes it: it
gives the key up itself once the server's agent has called in after the install, unless the team said to keep it, or
connected the server before that. Rotating and revoking are as below.

## Question

The PRD: connecting a server means "add our generated public key (or a one-time password)"; the security posture
asks for a "per-server Ed25519 key; the private half is encrypted at rest, never shown, and the user can revoke or
rotate it in one click"; and a v1 scenario reads "Revoking the SSH key after install leaves deploys working over
the agent connection". Weft made the key when a server was connected (decision 0016) and sealed it, but nothing
rotated it, revoked it, or installed with a password. How does a rotation keep Weft from locking itself out of a
server, what does revoking leave working, and how is a password used without being kept?

## Decision

- **Rotate**: `weft servers rotate-key <id>` (`POST /v1/servers/{id}/rotate-key`, the MCP tool `rotate_server_key`,
  a button on the server's row). Weft makes a new key, adds its public half to the SSH user's `authorized_keys`
  signing in with the old key, signs in with the new key to see that the server honours it, swaps old for new in
  its store by compare-and-set, and only then removes the old key, signing in with the old key itself. Each key's
  comment is `weft@<server>`, so a person reading the file knows whose it is.
  - A server that does not honour the new key (its sshd reads another file) keeps the old one: the store is left
    as it was, Weft removes the line it added, and says why.
  - A rotation that finds the key changed when it comes to swap (another rotation, or a revocation, got there
    first) has lost: it removes its own key and says the key changed meanwhile.
  - A key that no longer opens the server is not rotated: nothing changes, and Weft says to revoke it and rotate
    again, which makes a key to add by hand.
  - A server whose key was revoked gets a new key, stored, and the answer gives its public half to add, as
    connecting does.
- **Revoke**: `weft servers revoke-key <id>` (`POST /v1/servers/{id}/revoke-key`, `revoke_server_key`, a button).
  Weft forgets the key first, by compare-and-set (reading it again when a rotation moved it, three times at most),
  and then removes it from the server, signing in with it. A server Weft cannot reach has its key forgotten all
  the same, and the answer names the line to remove by hand. After that Weft has no way into the server over SSH,
  and needs none to run it: builds, deploys, freezing and waking go through the agent, which dials out with its
  own key (decision 0041). Installing again needs a key, so it says to rotate first; removing the server says
  what to run on it, as it does for one it cannot reach.
- **One key at a time.** Every change to `authorized_keys` adds or removes the line of one key (a line holds a
  key when one of its fields is the key itself, so a comment someone changed does not hide it); every other line,
  the owner's own among them, is kept as it was, and the file is written whole (a temporary file beside it and a
  rename) with its mode, through a symlink if it is one. Weft never removes "every line marked as Weft's": the
  model (below) found that a slow rotation tidying Weft's lines removes the key of the rotation that came after it,
  which the store holds. A line of Weft's can be left on a server only by a control plane that stops in the middle
  of a rotation, and nobody holds that key's private half: a new key's is kept only once it is stored, and an old
  key's goes when it is replaced. The script is `KeyEdit::script` in `weft-ports`, run with `sh -s` by every
  adapter; it writes only a plain public key line, which needs no quoting.
- **A one-time password**: `weft servers install <id> --password` reads it from `WEFT_SSH_PASSWORD` or one line on
  standard input, never from an argument (where `ps` and shell history would show it); the API takes `password`
  in the install's body; the dashboard has a password field beside Install. Weft signs in with it once, adds its
  key, keeps the server's host key as the first one it saw, and installs with its key. The password is never
  stored, logged, written to the activity log, or repeated in an error; the idempotency record keeps only a digest
  of the request, as for every write (decision 0031). A password the server refuses installs nothing and is said
  to be refused.
- **Modelled first.** `specs/tla/SshKey.tla`: two rotations and a revocation at once, each SSH run signing in at
  one step and changing the file at a later one, on a server that may not honour a line added. Weft is never
  locked out of a server whose key it holds, the owner's line is never removed, and once every run has ended the
  server honours no key of Weft's but the one it holds. Tidying by mark, swapping without signing in with the new
  key, removing the old key with the new one, leaving a losing rotation's key, and removing before forgetting each
  break the model.

## Consequences

- `RemoteShell` signs in with a key or a password, and edits `authorized_keys` by one key through a short script
  every adapter runs the same way; its contract suite holds the fake and the SSH adapter to both, the SSH
  adapter against a real `sh` in a temporary home, and the fake's `KeyEdit::apply` is tested against the script.
- A server's connection may hold no key (`ServerStore::swap_key`, compare-and-set); Postgres's key columns allow
  nothing (an expand-only migration).
- A rotation needs the server reachable; a revocation does not.
