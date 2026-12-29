# 0108: Servers Weft creates are locked down on their first boot

Date: 2026-12-07. Status: accepted. Who guesses SSH passwords on such a server is shut out for ten minutes: 2042.

## Question

The PRD's "Support at scale" promises "a locked-down image on servers we create". A server Weft made in a customer's
cloud account (decision 0021) booted the provider's own Ubuntu 24.04 with cloud-init installing Weft, and nothing
else: every port the server's programs opened answered the internet, SSH took the root password the provider had
mailed, and security updates waited for whatever the image did by default. Only an app's own ports were closed
(decision 0076). What does locked down mean for a server Weft made, how does it get there, and what of it reaches a
server a person connected?

## Decision

- **What, on a server Weft made.** The install script it runs on its first boot (`InstallSettings::locked_down`,
  set by `Release::cloud_script_for`) adds a section after the router's ports are chosen (`lockdown.rs` in the
  application, its rules and settings in the domain's `lockdown.rs`):
  - **A firewall that lets in SSH and the router alone.** An nftables table of its own, `inet weft_lockdown`, whose
    input chain drops by default and accepts what belongs to a connection the server made or took, loopback (where
    the router reaches the apps), ICMP and ICMPv6 (which IPv6 needs to work at all), DHCP's answers (which some
    providers give addresses by), and new connections to TCP 22 and the router's two ports, whichever the install
    chose (80 and 443, or the next free ones). It is appended to `/etc/weft/firewall.nft`, so the unit that closes the
    apps' ports loads it too, at every boot, and a reload replaces Weft's tables alone (`table`, `delete table`,
    `table`, as decision 0076's). Outbound is not limited: the agent calls the control plane and the team's bucket,
    builds fetch packages, and apps call what they call.
  - **SSH by key alone.** A drop-in sshd reads before its own file, `/etc/ssh/sshd_config.d/00-weft.conf` (sshd keeps
    the first value it reads): no passwords or keyboard-interactive sign-in, root by key alone, three tries a
    connection, no X11, agent or TCP forwarding. sshd checks it (`sshd -t`) before it is reloaded; one sshd would not
    start with is taken away again, and SSH is left as it was, with a warning in the install's output.
  - **Security updates by themselves.** `unattended-upgrades`, with `/etc/apt/apt.conf.d/52weft-upgrades` turning
    on the daily package lists and upgrade and never restarting the server by itself (a restart would take every app
    on it down at a moment nobody chose). The first run starts at once, in the background, after everything the
    install fetched.
  - **The kernel's safer settings.** `/etc/sysctl.d/60-weft.conf`: kernel pointers and its log hidden from users,
    no unprivileged BPF, no ICMP redirects taken or sent, no source routing, SYN cookies.
- **By cloud-init on the provider's own image, not an image of Weft's.** The PRD says "image". A prebuilt image would
  be one per provider, region and processor, rebuilt with every Ubuntu point release and every security fix, kept
  in each customer's account or shared from one of Weft's. The provider's current Ubuntu with this section on its
  first boot reaches the same server, already patched to the day it was made, with nothing to rebuild or keep. What
  a user meets is the PRD's promise: a server Weft made answers nothing but SSH by key and its router.
- **A server a person connected is left as they keep it.** Its install script has none of this
  (`Release::script_for`): Weft did not make it, may share it with what its owner runs, and changing how its owner
  signs in could lock them out. Only the apps' ports are closed, as before.
- **Removing Weft takes the firewall off with the rest.** `weft-uninstall` deletes `weft_lockdown` with `weft`, as
  it removes the unit that loaded both. The SSH, update and kernel settings stay: they are the server's own by then,
  and taking them off would open what they closed.

## Checked

- The rules, in a network namespace of the test's own joined to the machine by a virtual cable, never on the
  machine's own network (`crates/adapters/runc/src/lockdown_tests.rs`, as root): with listeners on 22, the router's
  8080 and 8443, 80, 443, an app port and Postgres's, only 22, 8080 and 8443 answer from outside; an app port answers
  on the server's own loopback; a TCP call and a datagram the namespace sends out are answered.
- sshd 9.6 (`sshd -T`) takes the drop-in over a file that allows passwords, root sign-in and six tries; apt
  (`apt-config dump`) reads the daily upgrades and no restart.
- The script: the section comes after the router's ports and before the firewall's unit starts; its heredocs write
  exactly the domain's text, the router's ports filled in; an sshd that refuses the drop-in leaves no drop-in behind;
  the script reads as shell; a connected server's has none of it (`install_lockdown_tests.rs`). Scenarios in
  `clouds.feature` and `install.feature`.
- By hand: e2e flow 97 (`docs/e2e.md`).

## Consequences

- A person who wants SSH on a server Weft made adds their key from the provider's console, which still takes the
  password the provider sent; Weft gives the provider no key of its own.
- Something else the person runs on the server and wants reached from outside needs a rule of their own in another
  table: a packet any table's input chain drops is dropped.
- The rules name the router's ports as its install chose them, which every later install keeps, so they stay true.
