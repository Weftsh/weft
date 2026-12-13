# 0189: A server's first install checks Weft's signature

Date: 2026-12-13. Status: accepted. Adds to decisions 0016 (connecting a server), 0060 (self-host and releases),
0069 (agents update themselves in stages) and 0108 (servers Weft makes).

## Question

Every release Weft publishes carries `SHA256SUMS.sig`, an Ed25519 signature over its `SHA256SUMS` made with Weft's
release key, and an agent takes a later release only once that signature checks against the key it was built with
(0069). A server's first install did less: the script the control plane writes for it downloaded the archive and
`SHA256SUMS` from the same place and checked one against the other. Whoever could answer for that place (a mirror,
a proxy on the way, a release host that is not Weft's) could hand a server an agent and a router of their own with
sums to match, and they would run as the server's agent from its first boot, before any later check could refuse
them (the threat model's gap 17).

## Decision

- The control plane is built with Weft's public key as the agent is (`WEFT_RELEASE_PUBLIC_KEY` at compile time; the
  Release workflow builds every binary with it), and writes it into each install script it makes, for a server a
  person connected and for one Weft makes in the team's cloud alike.
- The script fetches `SHA256SUMS.sig` beside the sums and checks it with `openssl pkeyutl -verify -rawin` (OpenSSL 3,
  on every supported system; the install puts the `openssl` package in place with the rest) before it reads the sums.
  A release with no signature, or one signed with another key, installs nothing, and the script says which. Only then
  is the archive checked against the sums, as before, and unpacked.
- The key never comes from anywhere the install downloads, so a release host cannot hand over its own key with its
  own binaries: it is in the script the control plane wrote, which reaches the server over SSH or as the cloud's
  user data, as the server's install key does. The control plane takes it only as 32 bytes in hexadecimal, so
  nothing else can reach the script by it.
- A control plane built without the key (a build from source) writes a script that checks the sums alone and says
  so as it runs, as an agent built without it takes no update and says so (0069). An operator's own builds are
  checked once their control plane is built with their key and their `SHA256SUMS` signed with its private half, as
  their agents' updates are. A released control plane installs only releases Weft signed, wherever
  `WEFT_RELEASES_URL` points.

## Consequences

- Tested by running the script's own function in bash against a release in a folder: a release Weft signed
  installs; sums a mirror rewrote to match an archive of its own, a release with no signature, and one signed with
  another key are each refused before anything is unpacked, and each of those tests passes only with the check in
  place (`crates/application/src/install_release_tests.rs`). The script carries the key it was given, lowercased, and
  refuses anything not shaped as one (`writes_weft_s_release_key_into_the_script_and_no_other_key_shape`).
- The heavy suites that install from releases they build (the timed setup, the VM matrix, the upgrade test) already
  build the control plane with the key they sign with, so each first install there is checked against it.
- `self-host.sh` installs its own server through the control plane's script, so that server is checked too; the
  control plane's archive and the `weft` command (`install.sh`, which also runs on macOS, whose OpenSSL is LibreSSL)
  are still checked by their sums alone, from the release the script itself came from.
