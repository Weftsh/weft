# 0180: An install key works until the server has its own

Date: 2026-12-11. Status: accepted. Adds to decision 0041 (each server's own key) and closes what decision 0179 left:
the key in a server's install no longer opens anything once its agent has the server's own key.

## Question

Every install carries its server's key: the script an SSH install runs, the script `weft servers install-script` prints,
and the first-boot script a server Weft makes is given as its cloud's user data (`Release::script` in
`crates/application/src/server_install.rs`). That key is the server's own key (`wsa1.`), the same every time it is
issued, and good for as long as the server is. Decision 0179 took the metadata service out of every container's reach,
but the key stays where the install left it: in the cloud's user data, which anything on the server outside a container
reads with no key (DigitalOcean serves it at `169.254.169.254`), in the install's environment file, and in a copied
command's history. Whoever reads it can act as the server: claim its builds, read its routing table, and be handed its
apps' keys.

## Decision

- **An install carries an install key, not the server's own key.** `wse1.<team>.<server>.<stamp>.<signature>`, where
  the stamp is the control plane's clock, in milliseconds, when the install was made, and the signature, under the same
  key that signs server keys, covers what it is for (`weft server install key v1`), the team, the server and the stamp
  (`crates/domain/src/install_key.rs`).
- **The control plane answers an install key with the server's own key**, in the answer's `x-weft-server-key` header
  (the header a change of the secret key already hands keys over in, decision 0176), and the agent keeps it in its
  data folder before it uses it, then calls with it from then on.
- **The store keeps two stamps per server and team**: `used`, the newest install key it has accepted, and `sealed`, the
  newest of those the server's own key has been used since. An install key is accepted while its stamp is newer than
  `sealed`, which raises `used` to it; a call with the server's own key moves `sealed` up to `used`, never further, in
  the same read that asks whether the server is retired. So:
  - once the agent has called with the server's own key, its install's key, and every one made before it, opens
    nothing: a copy read from user data, the environment file or a terminal is dead;
  - an answer lost on its way leaves the install key working, so the agent asks again and is handed the key again;
  - a request the old agent sent before the server was installed again seals only what was in use when it is served,
    so it never spends the new install's key before its agent has used it.
- **Modelled first** (`specs/tla/InstallKey.tla`): installs made one after another, lost answers, requests from before
  an install served after it, and a thief with a copy of every install key. `DeadOnceOwnUsed`,
  `NoLockoutWithoutThief` and `GetsIn` hold; spending a key the moment it is accepted, sealing up to the newest install
  made, and never sealing each break.
- **A spent install key is refused with how to go on**: 401, saying the key was used once the server had its own and
  to install the server again. The control plane says in its log that a used install key was tried, which means
  someone holds a copy.
- **Stamps, not a counter.** The stamp needs no write when an install is made, so printing a script stays a read. Two
  control planes whose clocks differ by more than the time between two installs of one server could stamp the later
  one older; its key is then refused once the earlier one is sealed, and installing again (with clocks in step) undoes
  it.

## Consequences

- A server installed from now on holds no lasting key anywhere its install wrote: not in user data, not in the
  environment file, not in the script. Its own key lives only in the agent's data folder, readable by the agent alone
  (mode 0600), as a key handed over by a change of the secret key already did.
- A server installed before this keeps calling with the server key its install gave it, which goes on working; installing
  it again, or a change of the secret key, gives it an install key and a kept key like any other.
- Running an install's script a second time, after its agent has its own key, leaves the server unable to call: the
  script removes the kept key, as every install does, and its install key is spent. Fetch a new script
  (`weft servers install-script`, or install over SSH again); every path Weft has does.
- The agent's loops call at once as it starts, and each answer to its install key hands it the server's own key: it keeps
  that one call at a time (`bins/agent/src/server_key.rs`), as two writing the file together could leave a half-written
  key in place, which a stop would have the agent start with, its install key spent.
- A script made but never run keeps a key that works until a newer install of that server is used. A key nobody ran
  opens a server nobody installed with it; what it can do is what the server's own key can.
- The corner case the model allows, undone by installing again: the server is installed again while its old agent's
  request with the server's own key is on its way, the new agent's install key is accepted, the old request is served
  after it, and the answer to the new agent is lost.
- Going back a release (decision 0175) keeps working: the agent the kill switch sends back starts with the kept key,
  which is the server's own key, and the control plane before this one checks it as it always has. Only an agent not
  yet handed its own key when the control plane goes back (the first seconds of an install) is refused by it, until it
  is installed again.
- A key pair per server, the agent proving it holds its private key on each call (the PRD's outbound mTLS connection,
  decision 0003), so that not even the kept key is a bearer secret: decision 0181, which also answers an install key
  signed by its own agent's key pair after that agent has used the server's own key.
