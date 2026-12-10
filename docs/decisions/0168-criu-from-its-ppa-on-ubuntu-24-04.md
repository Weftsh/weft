# 0168: CRIU from its own PPA on Ubuntu 24.04

Date: 2026-12-10. Status: accepted.

## Question

The PRD's lifecycle says "Freeze = checkpoint the container (CRIU with runc ...), snapshot to the customer's S3 or
disk, memory released", and its targets say "snapshot restore under 2 s". The install puts CRIU in where the system's
own archive has it (decision 0132), and Ubuntu 24.04's has none: not in `noble`, `noble-updates` or `noble-backports`
(their `universe` indexes read on 10 December 2026). Every server Weft makes in a team's cloud boots 24.04, and 24.04
is the oldest system Weft supports (decision 0091), so on most servers a frozen app was stopped and started afresh
when woken, not restored. A sweep of the PRD on 10 December found it.

## Decision

On Ubuntu 24.04 whose archive has no CRIU, the install takes CRIU from CRIU's own PPA on Launchpad
(`ppa:criu/ppa`, run by CRIU's maintainers), which carries 4.3 for 24.04 on x86-64 and arm64.

- **Trusted by its key alone.** The install writes the PPA's public key, as Launchpad names it for the PPA
  (fingerprint `4E2A 4871 5C45 AEEC 077B 4816 9B29 EEC9 246B 6CE2`, "Launchpad PPA for criu"), into
  `/etc/apt/keyrings/weft-criu.asc`, and the source's `Signed-By` names that file: apt takes the PPA's indexes only as
  that key signed them, and no other source is signed by it. The key is in the script, never fetched at install time;
  a test holds it to the fingerprint.
- **CRIU and nothing else.** `/etc/apt/preferences.d/weft-criu` pins everything from the PPA (`o=LP-PPA-criu`) at -1
  but `criu` and `libcompel1`, the library it ships with, at 500: whatever the PPA comes to carry, apt installs nothing
  else from it. Its other libraries (`libnet1`, `libprotobuf-c1`, `libnftables1` and the rest) come from Ubuntu's own
  archive. Unattended upgrades, on servers Weft makes (decision 0108), take only Ubuntu's security pocket, never the
  PPA.
- **Never in the way of the install.** The PPA's indexes are fetched once on their own (`Dir::Etc::SourceList` naming
  the PPA's source alone, the archive's lists kept); a server that cannot reach it goes on without CRIU, as before,
  saying so, and the PPA's files are taken away again so the server's own `apt update` never trips on them. CRIU goes
  in the install's one `apt-get install` with everything else.
- **Only where it is needed.** A system whose archive has CRIU (Ubuntu from 26.04, Debian 13) takes it from there,
  and a server that already has CRIU from anywhere is left as it is. Other systems go on without it.
- **Taken off with Weft.** `weft-uninstall` removes the key, the source and the pin; CRIU itself stays installed, as
  runc and the rest do.

## Why not something else

- **Servers Weft makes on Ubuntu 26.04**, whose archive has CRIU: the right default once the three providers' 26.04
  images are confirmed against their APIs, which needs the maintainer's tokens (the real-vendor contracts); and servers
  people connect on 24.04 would still go without.
- **A CRIU built by Weft and shipped in its release**: CRIU needs the kernel headers and libraries of the system it
  runs on, and its maintainers already build it for 24.04.

## Consequences

- On Ubuntu 24.04, as on 26.04, a frozen app wakes as the process it was, restored from its snapshot.
- Each 24.04 install fetches one more index (about 20 kB) from `ppa.launchpadcontent.net`; a server that cannot reach
  it is told, and freezes by stopping.
- CRIU on 24.04 is upgraded by whoever runs `apt upgrade` on the server, from the PPA, as its maintainers release it.

## Tested

`install_criu_tests.rs` runs the script's own `criu_package` with stand-ins for `apt-cache` and `apt-get`: the archive's
CRIU where it has one, the PPA on 24.04, the PPA taken away when it does not answer, nothing on other systems, and the
key's fingerprint read by gpg. `install_apt_tests.rs` runs the whole package step with an apt folder and os-release of
its own. On this sandbox (Ubuntu 24.04), the PPA's source and pin, in an apt root of their own, gave `criu` and
`libcompel1` 4.3 from the PPA, nothing else from it, and the rest from Ubuntu's archive (`apt-get -s install criu`).
The VM test on a fresh 24.04 (`tools/vm-test.sh ubuntu-24.04`) asserts that a frozen app wakes restored wherever the
agent says it snapshots.
