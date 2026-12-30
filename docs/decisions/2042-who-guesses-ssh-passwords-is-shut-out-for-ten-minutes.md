# 2042: Who guesses SSH passwords is shut out for ten minutes, and who signed in this week never is

Date: 2026-12-29. Status: accepted. Adds to 0108.

## Question

Whoever guesses a server's SSH passwords may go on for ever. Which address is shut out, for how long, by
what, and what keeps the server's owner from being shut out?

## Decision

**Five failed sign-ins from one address within ten minutes shut it out for ten minutes.** The rule is `Guesses`
(`crates/domain/src/ssh/guesses.rs`), which the runtime service tells of each failure and sign-in
(`bins/agent/src/ssh_guard.rs`).

- **While an address is blocked, more failures change nothing.** After the end it takes five new ones.
- **IPv6 counts, and is blocked, as its /64** (`rate_key`, 0056), what one host is usually given. An IPv4 address
  written as IPv6 is that IPv4 address.
- **What it remembers is limited**: 4096 addresses that failed and, apart from them, 1024 that signed in. The one told
  of longest ago goes first. Failing from very many makes it forget other guessers, never who signed in.
- **Off on a connected server until root on it turns it on**, as Weft does not change by itself how its
  owner gets in (0108). On by itself on a server Weft made.
- **nftables, not fail2ban.** Every Weft server has nftables (0076); fail2ban is one more package that could meet the owner's own.
- **A try at a user that `AllowUsers` or `DenyUsers` shuts out is not counted** (#2030), because it cannot succeed.

## What keeps an operator from being locked out

- **An address somebody signed in from in the last seven days is never blocked**, nor, with IPv6,
  is the rest of its /64. The 1025th to sign in within a week makes the first one like any other.
- **Loopback is never blocked**, nor `::/64`, which holds `::1`: a tunnel that ends on the server gets in.
- **Only failures count.** A refused key is none (#2030): an SSH client that offers five wrong keys is not guessing.
- **A block ends by itself after ten minutes** and is for new connections alone (#2043). A sign-in that works from a blocked
  address, over a connection already open, ends that block, in the table and in the count: who mistypes five
  times and then gets it right is not shut out.
- **A clock set back shuts nobody out.** Failures, and blocks, more than ten minutes ahead of the time now told count no
  more. Of two sign-ins the later time counts, so an address may stay known for longer than seven days, never for less.

## How a server follows it

- **Short runs of `journalctl`, every five seconds**, each from where the last one ended: none is left when the service ends,
  however it ends. A block comes up to ten seconds late.
- **It keeps nothing of its own.** As it starts it reads seven days again, and finds the same blocks. Until it has read them
  all, and while the journal cannot be read, it blocks nobody new.
- **Each `on` root writes counts from then**, by its file's time; sign-ins from before count too. `weft-ssh-guard on`
  (#2032) writes no second one.
- **It reports `on` only while it blocks and `off` only once the table is gone.** In between there is no report.

## Not chosen

- **Longer blocks for whoever comes back**: a mistake about an operator would last longer, and ten minutes after every five
  failures finds only the worst passwords. So too for connections opened before the block: sshd limits how many
  wait, and each one's tries.
- **A block of a single IPv6 address**: the guesser has 2^64 of them.
- **Counting wrong passwords through keyboard-interactive where PAM's line has no address (`UseDNS yes`) or is not written**
  (sshd 9.2, with a PAM module that tells the user why): that takes a reader that remembers a connection's earlier lines.
  Counting `Failed keyboard-interactive/pam` too would count some twice (`UseDNS yes`, no PTR record) and shut out who
  mistyped. The service warns of the first.
- **`journalctl --follow`**: it notices that the service is gone only when it next writes.
