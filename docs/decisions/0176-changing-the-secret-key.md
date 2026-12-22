# 0176: Changing the secret key

Date: 2026-12-10. Status: accepted. Changes decision 0041's "rotating every key means a new `WEFT_SECRET_KEY`, and
every server installed again".

## Question

`WEFT_SECRET_KEY` is the one secret the control plane is started with. Everything else it guards is derived from it:

- Every value it keeps sealed: variables, servers' SSH keys, cloud tokens, buckets' secrets and the answers kept under
  idempotency keys. OAuth codes are sealed too, but live for minutes.
- The key that signs servers' keys (decision 0041) and apps' keys (decision 0057).
- The key that signs preview grants, share links and routers' links (decision 0014).

A control plane started with another key opens none of the values, so they cannot be read. It lets no server or app
in, so every server must be installed again, and every link is refused. The runbook for a leaked key
(`docs/self-hosting.md`) could only say to treat it as a leak of every secret in the database. How does an operator
change the key without losing a value, refusing a server, or taking an app down?

## Decision

- **Three restarts, each of every control plane, as Kubernetes rotates its encryption keys.** Each restart moves the
  control planes one phase on:
  1. **Accept.** The operator sets `WEFT_SECRET_KEY_NEXT` beside `WEFT_SECRET_KEY`. A control plane then opens values
     and checks keys and grants under both, and still seals and signs under the old one. This makes every control
     plane accept the new key before any uses it.
  2. **Switch.** The new key goes in `WEFT_SECRET_KEY`, the old one in `WEFT_SECRET_KEY_BEFORE`. Each control plane
     now seals and signs under the new key, and still opens and checks under both.
  3. **End.** Once `weft secret-key status` says nothing is left under the old key, the operator removes
     `WEFT_SECRET_KEY_BEFORE`.

  A control plane that is alone on its database skips the first step: nothing else needs to accept the new key first.
  `self-host.sh rotate-secret-key` (`curl ... | sudo bash -s rotate-secret-key`) does steps 2 and 3 for a self-hosted
  install, waiting for the status in between. What waits on people (a deployment to deploy again, a server offline)
  it names and leaves switched; run again, it carries on and ends the change once nothing is left.
- **A switched control plane seals every value again.** A pass every 30 seconds reads each kind of sealed value a
  page at a time. It opens what is under the old key, seals it under the new one and writes it back. The write is a
  compare-and-set on the bytes it read, so a value a person changed in between keeps their change.
- **A server is handed its new key in the answer to a call.** When a switched control plane lets an agent in on a
  key signed under the old key, its answer carries the server's key under the new one in `x-weft-server-key`. The
  agent takes it only when it names the team and server its own key names. It writes it to `server-key` in its data
  folder (mode 0600) before using it, uses it from then on, and prefers it to `WEFT_AGENT_TOKEN` when it starts. The
  install's `/etc/weft/agent.env` stays as it is: the agent cannot write it, and `WEFT_AGENT_TOKEN` is only where it
  starts. A new install removes `server-key` as it writes `agent.env`, so the key it installs wins. Each server records the key it last called with as a short id. A control
  plane writes it when it differs from what that control plane last wrote, and again once a minute, so a record one
  control plane wrote is never left standing by another that saw the server call otherwise. The status counts the
  servers still on the old key, offline ones too, by name.
- **An app's key changes with its next deploy.**
  - From the switch, every build is given its app's key under the new key, and the revision records which key that
    was.
  - Until the end, the control plane accepts an app's key under either key.
  - A job's delivery carries the key the production revision was given, so an app built before the switch keeps
    taking its jobs.
  - The status lists the projects that have a deployment in service still keyed under the old key. A deploy, a
    variable change (decision 0109) or a rollback to a revision built since the switch gives it the new key. Ending
    the rotation before that cuts those apps off from Weft's API and their jobs.
- **Routers accept a grant under either key until the end.** From the moment a control plane accepts the next key,
  the routing table names every public key it checks grants under (`keys`, the one it signs with first) beside the
  one it signs with (`key`). So by the switch, every router that has had its table since accepts a sign-in made
  under the new key, and a share link, a preview session or a log grant made before the switch still opens. Once
  the rotation ends, the table names one key again, and grants signed under the old key stop at every router as
  its table arrives: preview sessions sign in again, and share links are made again. A router of a release before
  this reads only `key`, so it takes only grants under the key the control plane signs with.
- **A control plane refuses to start holding no key some sealed value is under.** Before it serves, it tries every
  sealed value it keeps under the keys it holds. If any opens under none of them, it says how many there are and which
  variable would open them, and stops. This stops an operator who ends too early, or who starts one control
  plane with an old configuration in the middle of a rotation. Apps keep serving meanwhile, as they do whenever the
  control plane is down.
- **A key that is truly lost has a way out.** `WEFT_SECRET_KEY_LOST=1` starts a control plane that holds no key some
  values are under. Those values stay as they are, unread: reading one says it does not open, as before, and the
  status counts them, so the operator knows what to set again at its source. Without it, a lost key would leave the
  control plane unable to start at all.
- **What the status says.** `weft secret-key status` (`secret_key.status`, for the operator alone) gives:
  - this control plane's phase;
  - the id of each key it holds;
  - how many values of each kind are under the old key;
  - the servers and deployments still keyed under it.

  "Nothing left" is all of those at zero. It is in the contract like every operation, so the API, the CLI and MCP
  all have it.
- **What is modelled.** `specs/tla/SecretKey.tla` holds that no phase leaves a value some control plane cannot open
  or a server some control plane refuses. It also holds that the pass loses no write, and that once every control
  plane is switched everything comes under the new key. Three shortcuts must break:
  - switching a control plane while another holds the old key alone;
  - writing back without the compare-and-set;
  - ending once every control plane is switched without asking what is left.

## Why

- A leak of `WEFT_SECRET_KEY` is the worst a self-hoster can have short of the database itself. Before this, the only
  remedy was every secret replaced at its source and every server installed again. A key that changes in three
  restarts can be changed when it is only suspected, and as a habit.
- Each phase widens what is accepted before anything starts using the new key, and narrows it only once nothing needs
  the old. This is how Kubernetes, Rails and most stores that encrypt at rest rotate, and the model holds it.
- No table of control planes or heartbeats is added. The operator restarts the control planes anyway, and the start
  check and the status catch the two mistakes that lose something.

## What this leaves for later

- Redeploying, by itself, every deployment still keyed under the old key. Today the status lists them for their
  teams or the operator to deploy again.
- A table of the control planes on a database and the keys each holds, so a control plane could refuse to switch
  while another has not accepted the new key. Today the operator's order and the start check stand in for it.
- Keeping the values in an outside key store (KMS, Vault) that seals them under its own key.

## Changed 21 December 2026: idempotency keys' fingerprints

What a request under an idempotency key asked is kept as an HMAC under a key derived from the secret key (decision 0031).
It is checked under both keys while the key changes, as grants are, and is not made again under the new one: the request
it was made of is not kept. Once `WEFT_SECRET_KEY_BEFORE` is gone, a request sent again under a key taken before the
switch is refused (`400`, use a new key) until that key's day is out. It is not counted by the status: nothing is lost,
and nothing runs twice.

## Changed 21 December 2026: one key, however its letters are cased

The keys that sign servers' and apps' keys were hashed from the text of the secret key, and everything else from its
bytes, so the same key put back in capitals started, opened every value, and refused every server and app. The key is
read once (`SecretKey` in the crypto adapter) and everything is made from that, from lower-case text where text is
hashed, which is how `openssl rand -hex 32` writes it, so no key in use changes. What a key written in capitals signed
before is still taken while it stays written so. A job's delivery carries the key made from the bytes, so an app
deployed under such a key takes its jobs again from its next deploy: a revision's record names its key by the bytes
too, and cannot say which text it was hashed from.

Going back a release: the control plane before this one knows only what a key in capitals signed itself, so it refuses
every server installed and every app built since the new one started, until the new one runs again. A key in lower case
signs the same in both, and nothing happens.

## Changed 21 December 2026: marketplace services' secrets

Migration 0089 (decision 0214) added two sealed columns this change did not know of: a marketplace service's password
and the secret of the bucket it is backed up to. A change of the key would have left both behind and the status would
have said nothing was left. They are two more kinds now (`service_passwords`, `backup_secrets`), sealed again by the
pass, counted by the status and tried at the start like the rest. `cargo xtask check` refuses any column of bytes that
`crates/adapters/postgres/src/sealed.rs` does not read and write again (`xtask/src/security/sealed_columns.rs`), so the
next one cannot be left out.
