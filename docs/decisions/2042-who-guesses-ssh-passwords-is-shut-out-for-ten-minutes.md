# 2042: Who guesses SSH passwords is shut out for ten minutes, and who signed in this week never is

Date: 2026-12-29. Status: accepted. Adds to 0108.

## Question

0108 locks SSH down on a server Weft made and leaves a connected server as its owner keeps it. On both, whoever guesses may
go on for as long as they like. Which address is shut out, for how long, by what, where, and what keeps that from ever
shutting out the person whose server it is?

## Decision

**Five failed sign-ins from one address within ten minutes shut it out for ten minutes.** The rule is `Guesses` in
`crates/domain/src/ssh/guesses.rs`: pure code, told of each failure and each sign-in with its address and time. Nothing on a
server uses it yet.

- **While an address is blocked, more failures change nothing.** After the end it takes five new ones.
- **IPv6 counts, and is blocked, as its /64** (`rate_key`, 0056), which is what one host is usually given. An IPv4 address
  written as IPv6 is that IPv4 address.
- **What it remembers is limited**: 4096 addresses for their failures and, apart from them, 1024 for their sign-ins. At a
  limit, the address told of longest ago goes first, by the order it was told and not by the clock. Whoever fails from very
  many addresses can make it forget other guessers, never who signed in: only a sign-in takes a place there.
- **Off on a connected server until root on it turns it on**, for 0108's reason: Weft did not make it, and does not change by
  itself how its owner gets in. On by itself on a server Weft made.
- **nftables, not fail2ban.** Every Weft server has nftables already (0076). fail2ban would be one more package to install on
  servers that are running, and could meet the owner's own setup of it.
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
  times and then gets it right is not shut out. #2031 builds that; until then `signed_in` leaves the block.
- **A clock set back shuts nobody out.** Failures, and blocks, more than ten minutes ahead of the time now told count no
  more. Of two sign-ins the later time counts, so an address may stay known for longer than seven days, never for less.

## Not chosen

- **Longer blocks for whoever comes back**: more to remember, and a mistake about an operator would last longer. Ten
  minutes after every five failures is already too slow to find any but the worst passwords. That holds too for whoever
  opens several connections first: those may finish their tries after the block, but sshd limits how many wait to sign in
  and how often each may try.
- **Giving the block's address as a single IPv6 address**: whoever loads it could then block one address of the 2^64
  the guesser has. The answer is an `IpNet`, the /64 itself.
