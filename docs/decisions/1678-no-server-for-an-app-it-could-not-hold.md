# 1678: No server is added for an app that it could not hold

Date: 2026-12-28. Status: accepted. Adds to 0025, 0177 and 0257.

## Question

The autoscaler adds a server while an app waits that fits on none. An app set to more than a new server has would get one
server after another, up to the account's limit, and still wait. How does Weft know what a new server has, before it makes
one?

## Decision

**An app waits for a server only where a new one would hold it.** How large that is, is known in this order:

1. what the newest server that Weft made in the account, of the account's size, reported as its memory;
2. what the provider lists for that size, less one eighth;
3. not at all, where the provider does not answer or does not list the size. Every app counts then, as before.

The provider is asked only when an app is left without room and no server of that size has reported, once a look. An app of
a failed server counts with what the failover would give it on a new server: its own figure, else the 512 or 256 MB of its
environment, else nothing.

**A server that is being drained is kept for an app that only it could hold.** After an account's size was made smaller, an
older and larger server may be the only one with room. Where Weft made it and it still runs apps, an app that no new server
would hold counts with what it would take there, by the rule that places it on an active one, and beside the other apps that
count for that room. The look then stops the drain (`Undrain`) and adds nothing. Where several are being drained, one that
such an app counts for comes before the one with the lowest id. A server that runs nothing any more is destroyed before
anything that waits is weighed, as before. (#1708)

**One eighth**, because a server reports less than its size is sold as: the kernel keeps some, and a larger part of a small
server. A server that runs nothing is destroyed, and its row and its size go with it. With the size as it is sold, an app
between the two figures would have servers made and destroyed for ever. What it costs: an app in that eighth gets no server
while none of that size has reported. A size whose servers report less than seven eighths could still go round, within the
account's limit.

**Nothing is stored.** Everything it goes by is there already. The commands and the words of a deploy that waits are to ask
the same function (`Clouds::new_server_mb`), so nobody is told another figure.

## Not chosen

- **A table of what each size once reported**: more exact, and not worth a migration for one eighth.
- **Picking a larger size for the app**: the team picks the size, and pays for it.
