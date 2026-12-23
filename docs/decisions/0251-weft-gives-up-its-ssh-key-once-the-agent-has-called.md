# 0251: Weft gives up its SSH key to a server once the server's agent has called in

Date: 2026-12-23. Status: accepted, built by #457 to #461. Once #461 is, it changes the "until a person revokes it" of
decision 0070.

## Question

Weft needs its SSH key to install a server, and for nothing routine after (decision 0070). When may it give the key up
by itself, with an install, a rotation, a revocation or another control plane at work at the same moment?

## Decision

Weft gives a server's key up when all of this is true:

1. It holds a key, and the team has not said to keep it.
2. `install_keys.sealed` (decision 0180) is greater than the key's **mark**.
3. No install over SSH is running.
4. The newest install over SSH, if any, does not stand against it: `sealed` is its stamp or newer if it worked, and
   newer than its stamp if it failed.

- **The mark** is 0 for the key made at the connect. A key `rotate-key` stores where none was held gets a new install
  stamp, taken after the rotation saw that none is held and before it stores the key. Replacing a held key keeps it.
- **The choice to keep** counts from the moment the install that says so begins, stays when one held key replaces
  another, and ends when the key is revoked.
- **One step each in the store**: an install begins only while the key it read is still held; giving up checks all four
  again and forgets the key. Then Weft signs in with it once, to take its line off. If it cannot, the line can stay.
- **A turn does it, not the install.** The script starts the agent, so its first call can come before the install has
  answered or after, on another control plane. A turn goes on after a restart, and covers installs by the script.
- **The proof is the call with the server's own key**: that agent reached Weft, was handed the key and kept it. That a
  script ended well does not say so.
- **The mark is not `used`**, which moves only when an install's key is first accepted: an install made before the key
  was stored, whose agent calls after, would pass for a later one and cost the server its new key.
- **An install that never said how it ended** counts as running for 12 minutes from its beginning, then as failed; if
  it says later, as it ended. One can take longer: 12.5 minutes, 14 with a one-time password, with the SSH adapter's
  limits of 20 seconds. But its last sign-in is over within about 4 minutes, so then it needs the key no more.

Modelled first: `specs/tla/SshKeyGivenUp.tla`; its claims and broken versions are in `specs/README.md`.

## Consequences

- **The stamps rest on clocks**, as in decision 0180. Two control planes whose clocks differ by more than the time
  between a `rotate-key` and an install can take one for the other. The key then goes too early, and `rotate-key` makes
  a new one, or it stays until the next install.
- **A gap TLC found**: between a rotation's stamp and its storing the key, another rotation stores one, an install is
  made, and that key is revoked. The install then counts as later than the key stored last, which can go too early.
  Storing only if no key was stored since the rotation looked would close it.
- **Two overlapping installs** can cost Weft the key while the agent is refused. One over SSH is asked for; one by the
  script is made after it, runs, and its agent calls; then the first one's script runs. Its agent's key is older than
  the last accepted: refused, but the key goes. `rotate-key` and installing again mend it. The rule stays, and #458
  adds nothing: that would hold the key after harmless overlaps too. Moving the mark to `used` when such an
  install ends would close it, unless it ends after its 12 minutes.
- **A control plane that stops between forgetting a key and taking its line off** leaves the line. Nobody holds its
  private half, as decision 0070 says of a rotation.
- A call the old agent sent before an install can count for the new one, once that one's install key is accepted
  (decision 0180's corner case).
