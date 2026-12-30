# 2042: Who guesses SSH passwords is shut out for ten minutes, and who signed in this week never is

Date: 2026-12-29. Status: accepted. Adds to 0108.

## Question

On a server Weft made and on a connected one, whoever guesses SSH passwords may go on for as long as they like. Which address
is shut out, for how long, by what, and what keeps that from ever shutting out the person whose server it is?

## Decision

**Five failed sign-ins from one address within ten minutes shut it out for ten minutes.** The rule is `Guesses` in
`crates/domain/src/ssh/guesses.rs`: pure code, which the runtime service tells of each failure and sign-in
(`bins/agent/src/ssh_guard.rs`).

- **While an address is blocked, more failures change nothing.** After the end it takes five new ones.
- **IPv6 counts, and is blocked, as its /64** (`rate_key`, 0056), which is what one host is usually given. An IPv4 address
  written as IPv6 is that IPv4 address.
- **What it remembers is limited**: 4096 addresses for their failures and, apart from them, 1024 for their sign-ins. At a
  limit, the address told of longest ago goes first. Whoever fails from very many addresses can make it forget other
  guessers, never who signed in: only a sign-in takes a place there.
- **Off on a connected server until root on it turns it on**, for 0108's reason: Weft did not make it, and does not change by
  itself how its owner gets in. On by itself on a server Weft made.
- **nftables, not fail2ban.** Every Weft server has nftables (0076); fail2ban is one more package, and could meet the owner's own.
- **A try at a user that `AllowUsers` or `DenyUsers` shuts out is not counted**, because it cannot succeed. The reader of
  sshd's lines leaves it out (#2030); this rule is never told of it.

## What keeps an operator from being locked out

- **An address somebody signed in from in the last seven days is never blocked**, however often it fails, nor, with IPv6,
  is the rest of its /64. The 1025th address to sign in within a week makes the first one an address like any other.
- **Loopback is never blocked**, so a tunnel that ends on the server gets in. That goes for all of `::/64`, since a
  block of it would hold `::1`.
- **Only failures count.** A refused key is none (#2030): an SSH client that offers five wrong keys is not guessing.
- **A block ends by itself after ten minutes** and is for new connections alone (#2043). A sign-in that works from a blocked
  address, over a connection that was open already, ends that block, in the table and in the count: whoever mistypes five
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
  failures finds only the worst passwords. That holds too for connections opened before the block: sshd limits how many
  wait, and the tries of each.
- **A block of a single IPv6 address**: the guesser has 2^64 of them.
- **`journalctl --follow`**: it notices that the service is gone only when it next writes.
