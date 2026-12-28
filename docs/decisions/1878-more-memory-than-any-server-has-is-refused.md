# 1878: More memory than any server could hold is refused as it is set

Date: 2026-12-28. Status: accepted. Adds to 0257 and 1678.

## Question

A project may be set to 65,536 MB, and most teams have no server with that. Which amounts are refused as they are set, and
which are left to the deploy, which waits and says why?

## Decision

**Only what is sure to be too much is refused**, with everything else in the request: more than the largest server of the
team has in all, and more than a server has that Weft would add, which is asked of what the autoscaler goes by (decision
1678).

- Every server that is not removed counts: one that is draining, offline or labelled for something else too. Those are a
  person's to change, and the setting may come first.
- So does the size in an account that only says what it would do, or that is at its limit. One whose scaling is off does not.
- Nothing is refused while any of it is not known: no server yet, one that has not said its memory, a provider that does not
  answer. The provider is asked only where no server there is could hold it.
- `default` is never refused.

A setting may still be more than the servers have later, once the largest is removed. Its next deploy waits, and says so.
