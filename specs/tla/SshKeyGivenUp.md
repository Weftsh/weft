# `SshKeyGivenUp.tla`

## What it models

When Weft gives its SSH key to a server up by itself (decision 0251), beside the rotations and revocations of
`SshKey.tla`, which it extends: installs over SSH (stamped, begun in one step of the store while the key they read is
still held, signing in twice, ending well or badly or cut off), installs by the script, made at one time and run later
or never, the agent's calls with an install's key and with the server's own, the team's choice to keep the key, the
stamp a rotation takes when it finds no key, and a turn on each of two control planes that forgets a key that is due and
then takes its line off, or does not come to it

## What was checked

**Yes**, every CI run that touches a spec: every state of `SshKeyGivenUpMC` (85,437 of them: an install over SSH, one by
the script, a rotation and a revocation) and of `SshKeyGivenUpTwoMC` (35,240: two installs over SSH and one by the
script) and of `SshKeyGivenUpRotatedMC` (9,695: an install over SSH, one by the script and a rotation that nobody
follows with a revocation), all with liveness. Ten broken versions must break: giving up while an install runs, reading
that the key is due and forgetting it in two steps, an install that begins without asking whether its key is still held,
counting an install as failed while it can still sign in, not looking at the mark, taking `install_keys.used` as the
mark, giving up after an install that failed, a rotation that forgets the choice to keep the key, one that moves the
mark of the key it replaces, and an install cut off that counts as running for ever

## What `SshKeyGivenUp` claims

Weft gives a key up by itself, in one step of the store, when it is due: the team has not said to keep it,
`install_keys.sealed` is past the key's mark, no install over SSH runs, and the newest one does not stand against it
(decision 0251). What must never happen is said in what the model remembers for itself (which installs' agents have
called, which installs were made before a revocation), not in the stamps the rule goes by.

- `InstallKeepsItsKey`: Weft itself never gives up a key an install over SSH has still to sign in with. A person's
  revocation or rotation may end an install, as before. `must-fail-while-running`, `must-fail-two-steps` (an install
  begins between the look and the forgetting), `must-fail-begin-blind` and `must-fail-overdue-early` break it.
- `KeptStays`: nor one the team said to keep, from the moment the install that said so begins. The choice stays when one
  held key replaces another, and ends when the key is revoked. `must-fail-keep-lost` breaks it.
- `NewKeyWaits`: nor one `rotate-key` made after a revocation, until the agent of an install made after that revocation
  has called with the server's own key. `must-fail-no-mark` breaks it, and so does `must-fail-mark-used`: an install made
  before the revocation, whose agent first calls after `rotate-key`, costs the server its new key.
- `ProvenFirst`: nor one while the newest install over SSH has failed, or has worked and its agent has not called with
  the server's own key, and no newer install's agent has either. `must-fail-after-failed` breaks it.
- `NeverLockedOut` and `OthersKept`, as in `SshKey`. `TidyBeside` is its `Tidy` beside the turns: a key given up is off
  the server too, unless Weft could not reach the server or the control plane stopped before it took the line off.
- `AllEnd`: every run ends. `DueGoes`: a key that goes on being due is forgotten. `OrdinaryGoes`: the rule shuts out no
  ordinary install. One made after the key was stored, the newest there is, which worked if it was over SSH and whose
  agent then calls with the server's own key, ends with no key held, unless the team said to keep it.
  `SshKeyGivenUpTwoMC.must-fail-never-overdue.cfg` breaks it: an install cut off counts as running for ever.
  `SshKeyGivenUpRotatedMC.must-fail-mark-moved.cfg` does too: replacing a held key moves its mark, so the install before
  it counts no more and the new key stays. Only a configuration without a revocation can show that.

There is no clock: an install that never said how it ended counts as failed at any moment after it can no longer sign in.
Not modelled: a one-time password (`SshKey.md`); control planes whose clocks differ (decision 0251); and a call the old agent
sent before the server was installed again, which can count for the new agent once that one's install key is accepted
(`InstallKey` has it). "That revocation" is the one the rotation saw. In the moment between the stamp a rotation takes and
its storing the key, another rotation, an install made and another revocation can all fit: that install then counts as
later than the key. No configuration has more than one rotation, so none reaches it; TLC finds it with two rotations
and two revocations.

Nor is it claimed that the agent on the server can still call when the key goes: an older install over SSH whose script
runs last, after a newer install's agent has called, leaves one that is refused (decision 0251 says why the rule stays).

The code is held to it by the contract of `SshInstallStore` (`crates/testkit/src/ssh_installs.rs`), a case for each part of
the rule with its refusal, which Postgres and the fake both pass, and by two sessions on Postgres that begin an install and
give the key up at once, in either order (`crates/adapters/postgres/src/ssh_installs_tests.rs`), and by the order of
an install's own steps (`crates/application/src/server_install_written_tests.rs`): begun before its first sign-in, the one
with a one-time password included, and only while the key it read is held, and ended after its last. A turn's own steps,
and a rotation, a revocation or a removal between them, are in `crates/application/src/ssh_key_given_up_tests.rs`, and the
whole of it in `specs/features/ssh-keys.feature`.
