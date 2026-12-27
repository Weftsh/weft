----------------------------- MODULE StepToldMC -----------------------------
EXTENDS StepTold
MCPlanes == {"p1", "p2"}

Step(from, to, says) == [from |-> from, to |-> to, says |-> says]

\* A move's table in small: staged with no entry, switched with one or called off with one, and from the switch on ended
\* with one, or by a failover, whose step brings its own entry and the move's.
MCSteps ==
    {Step("booked", "staged", 0), Step("booked", "cancelled", 1),
     Step("staged", "switched", 1), Step("staged", "cancelled", 1),
     Step("switched", "done", 1), Step("switched", "failed", 2)}
=============================================================================
