# 0257: An app gets the memory its project says

Date: 2026-12-23. Status: accepted, built with epic #371. It adds to 0024 and 0071.

## Question

Every production sets 512 MB aside and every preview 256. How may a person say another figure, and when does it hold?

## Decision

1. **128 to 65,536 MB, in whole megabytes.** On Linux with Node 22, each app in a memory cgroup of its own, a plain Node server
   and an Express app answered 13,000 requests in 128 MB, 16 at a time, holding under 40. A small Next.js 15 app held 101 MB
   with one visitor, was killed at 128 with 16, and ran in 192 and 256. So the setting says that Next.js needs 256 or more.
2. **More is set aside as a deploy starts, less once it is live**: the live version never has less than it went live with, and
   a failed deploy takes nothing away. What it had raised stays until the next deploy.
3. **The figure is production's or the previews', not a deployment's.** A rollback or promote keeps it, so neither waits for
   room. A changed setting waits for the next deploy.
4. **A running process is lowered only while it uses less than the new limit**, or the kernel would kill it. Else it gets it
   when it next starts.
5. **An app with workers sets it aside once, and each process is held to it**, as today: counting each would set aside more
   for the apps there are, and how many there are is known only after the build.
6. **An app whose larger figure does not fit moves** to a server with room whose agent takes figures, as a drain moves it, and
   is deployed there. A server that cancelled the move is not tried again for that deploy, or it would go on without end.
   With none left the deploy waits and says why.
7. **An agent from before this holds apps to 512 or 256 MB**, so that is set aside there, and the app says so. Others are chosen
   first, and the autoscaler never gives an app less than it has.
8. **"Room for N more apps" counts apps of 512 and 256 MB**, and says so: an app that sets nothing gets that.
9. **A failed server's app runs with less rather than not at all**, with 512 or 256 MB, and the activity log says so.

## What the model changed

`specs/tla/AppMemory.tla` is the rule for each step of a deploy and a move. The deploy that **has the say** over the figure,
the newest handed out, is kept with it. The rule as planned failed in three places, and left the fourth open:

- **The live deploy's figure is set aside in a step of its own, which any later look may take** (`must-fail-once`). While a
  drain's move holds the old figure on the target, nothing may change. A report that came then, and was not followed up, left
  the old figure set aside after the move.
- **An agent is told the live deploy's own figure while that deploy has the say, else what is set aside** (`must-fail-raised`).
  Until the step above that is still the old, larger one: the agent would raise the new process to it, and by choice 4
  might never lower it.
- **A move for memory gives the say to the deploy it is for** (`must-fail-returned`). A repeated report of the one before would
  set its smaller figure again, and another app could take the room.
- **An older deploy handed out again** after a newer one gets what the app has set aside: it never raises it or moves the app.
