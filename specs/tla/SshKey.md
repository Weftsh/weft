# `SshKey.tla`

## What it models

A server's SSH key rotated and revoked (decision 0070; `crates/application/src/ssh_key.rs`): the control plane's store,
changed by compare-and-set, and the lines the server's sshd honours, the owner's own among them; two rotations and a
revocation at once, each SSH run signing in at one step and changing the file at a later one; a server that may not
honour a line added; a revoked key replaced by one for the owner to add by hand

## What was checked

**Yes**, every CI run that touches a spec: every state of `SshKeyMC` (2,108 of them: two rotations and a revocation),
with every run ending. Five naive versions must break: tidying every line marked as Weft's, swapping without signing in
with the new key, removing the old key signing in with the new one, a rotation that lost leaving its key, and a
revocation that removes the key before forgetting it

## What `SshKey` claims

- `NeverLockedOut`: the key Weft holds for a server is one the server honours, unless Weft has just handed it to
  the owner to add by hand. A rotation adds its key and signs in with it before swapping it in, and removes the old
  key only after the swap; a revocation forgets the key before removing it.
- `OthersKept`: the owner's own line is never removed. Every change adds or removes one exact line.
- `Tidy`: once every rotation and revocation has ended, the server honours no key of Weft's but the one Weft holds.
  A key that left the store is removed by the one run that moved the store away from it, signing in with that key
  itself, which nothing else removes; a rotation that lost removes its own key.
- `Ends`: every rotation and revocation ends; a revocation that keeps losing to rotations stops after three reads.

`SshKeyMC.must-fail.cfg` tidies as a cleanup would, leaving only the new key among the lines marked as Weft's: a
rotation that won but is slow to tidy removes the key of a rotation that came after it, the one the store holds.
`SshKeyMC.must-fail-unverified.cfg` swaps without signing in with the new key: a server whose sshd reads another
file is left with a store key it does not honour. `SshKeyMC.must-fail-dropwithnew.cfg` removes the old key signing
in with the new one: a revocation or a later rotation can remove the new key first, and the old one stays.
`SshKeyMC.must-fail-noundo.cfg` leaves a losing rotation's key on the server. `SshKeyMC.must-fail-removefirst.cfg`
removes a revoked key from the server before forgetting it, so the store holds a key the server no longer honours.

Not modelled: a one-time password. An install with one adds the line of the key it read, so a person who revokes or
rotates in that moment can be left with a line on the server whose private half Weft no longer holds. A turn that gives
the key up (`SshKeyGivenUp.md`) cannot cause that: it gives nothing up while an install runs.
