# 0254: An account at its limit says why its apps stay

Date: 2026-12-23. Status: accepted. It adds to 0073 and 0246.

## Question

Weft evens servers out (0246), but not every app may move. With the account at its limit, one server nearly empty and
nothing that can go there, what does Weft say, and where?

## Decision

- **When.** The account is at its limit, two servers are 30 points apart, no move of the team is on its way, and the rule
  finds no app to move.
- **What.** What the emptiest server has unused, then at most three reasons, those that hold the most memory first. Each app
  counts for the first thing the rule itself refuses it for (`autoscale_even::kept_by`), so the words cannot say other than
  what Weft does.
- **"No app on srv_1 is small enough"** is said only where that is so of every app there. Beside a small one that something else
  keeps, the big one gives no reason.
- **A drain is named only where it empties the server.** A custom domain keeps an app until a person drains its server, and
  a drain takes every app there. So they are placed first as the drain does (`autoscale_stays/drain.rs`). Where one
  fits nowhere, the drain would be refused, or stop with half of the apps moved and a DNS record to change: the sentence then
  says what is missing. It also names no drain where the drain is taken but an app may not run after it: one that would go to
  another kind of processor (0094), or one deployed from a folder (0096), whose build may be on that server alone.
- **Autoscaling that is not on** is said alone, whether or not an app could go. It names the account the autoscaler scales, the
  first that is not `off`, since turning on another changes nothing. With every account `off`, each at its limit names itself.
- **The same words** are in `clouds.list`, in the reason of a hold in the activity log, and in its mail
  (`weft_domain::stays`).
- **An app from a folder is said to have its build on one server alone** only where the team is known to have no bucket. Of
  one whose build the bucket has not, or has not said that it has, a hold says nothing, as `clouds.list` does, which asks no
  bucket: the build may be there a minute later, and nobody has to do anything for it (#1654). Where it could not be read
  whether the team has a bucket, a hold beside such an app says only why it holds, and the list fails. So what a bucket
  answers decides what a look does, and never becomes a reason that a person reads.
- **`clouds.list` reads no metrics.** Pages ask for it often. It takes every server as quiet, so only the log says that a
  server's processors are at work. Where apps are is read for an account at its limit alone, in as many statements for fifty
  projects as for one.
