---------------------------- MODULE FolderUpload ----------------------------
(***************************************************************************)
(* One folder's upload, deployed from the CLI (decision 0096;              *)
(* crates/domain/src/upload.rs, crates/application/src/uploads.rs).        *)
(*                                                                         *)
(* The CLI sends the archive whole, to the team's bucket or the control    *)
(* plane, then asks for a deploy that names it; several deploy requests    *)
(* may name the same upload at once (a retry, two terminals), through two  *)
(* control planes. A deploy marks the upload's record as deployed by its   *)
(* revision, refusing one deployed already or past its hour, and queues    *)
(* the build. The build's server fetches the archive; once the build is    *)
(* over, its archive goes, then its record. The control plane's sweep      *)
(* removes an upload nobody deployed once its hour has passed, or one      *)
(* whose build never ended once a day has; it removes the archive first,   *)
(* then the record, and a removal of the archive may fail and be tried at  *)
(* the next pass. Time is two flags: an hour has passed; a day has.        *)
(*                                                                         *)
(* Naive = TRUE: a deploy reads the record and writes it in two steps      *)
(* (check, then set), so two requests can both deploy it.                  *)
(* Unfenced = TRUE: a deploy does not refuse an upload past its hour, so   *)
(* the sweep can take the archive of a deploy that has just been made.     *)
(* Unordered = TRUE: the sweep removes the record first, then the archive, *)
(* so a removal of the archive that fails leaves it with nothing to find   *)
(* it by.                                                                  *)
(* Lingering = TRUE: the URL the archive is sent to works past the hour   *)
(* (it lasts 15 minutes), so the archive can land after the sweep has     *)
(* removed it and before it removes the record.                           *)
(* Forgetful = TRUE: deleting the project deletes the record with its     *)
(* other rows (decision 0193), whatever has been sent or still may be.    *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Deploys,    \* the deploy requests naming the upload
    Naive,
    Unfenced,
    Unordered,
    Lingering,
    Forgetful

VARIABLES
    project,    \* "there", or "gone": deleted
    archive,    \* "absent" (not sent yet), "whole", or "gone"
    record,     \* "kept" or "gone": the upload's row in the control plane
    deployed,   \* the request whose revision it was deployed as, or None
    asked,      \* asked[d]: "idle", "read" (Naive: read it as not deployed), "made", or "refused"
    build,      \* build[d]: "none", "queued", "fetched", "ended", or "lost" (its archive was gone)
    hour,       \* an hour has passed since the upload was made
    day,        \* a day has
    sweeping    \* the sweep's second step is due: "no", or which of "record" or "archive" it removes next

vars == <<project, archive, record, deployed, asked, build, hour, day, sweeping>>

None == "none"

Init ==
    /\ project = "there"
    /\ archive = "absent"
    /\ record = "kept"
    /\ deployed = None
    /\ asked = [d \in Deploys |-> "idle"]
    /\ build = [d \in Deploys |-> "none"]
    /\ hour = FALSE
    /\ day = FALSE
    /\ sweeping = "no"

TypeOK ==
    /\ project \in {"there", "gone"}
    /\ archive \in {"absent", "whole", "gone"}
    /\ record \in {"kept", "gone"}
    /\ deployed \in Deploys \cup {None}
    /\ asked \in [Deploys -> {"idle", "read", "made", "refused"}]
    /\ build \in [Deploys -> {"none", "queued", "fetched", "ended", "lost"}]
    /\ hour \in BOOLEAN /\ day \in BOOLEAN
    /\ sweeping \in {"no", "record", "archive"}

\* The archive arrives whole, by a URL that stops working well within the hour.
Send ==
    /\ archive = "absent"
    /\ Lingering \/ ~hour
    /\ archive' = "whole"
    /\ UNCHANGED <<project, record, deployed, asked, build, hour, day, sweeping>>

Tick ==
    /\ ~day
    /\ hour' = TRUE
    /\ day' = hour
    /\ UNCHANGED <<project, archive, record, deployed, asked, build, sweeping>>

\* What a deploy may take, by its compare-and-set on the record alone: kept, never deployed, and (unless Unfenced)
\* within its hour. The CLI deploys only once it has sent the archive; whether the archive is still there is the
\* build's to find out.
Deployable == project = "there" /\ record = "kept" /\ deployed = None /\ archive # "absent" /\ (Unfenced \/ ~hour)

Make(d) ==
    /\ asked' = [asked EXCEPT ![d] = "made"]
    /\ build' = [build EXCEPT ![d] = "queued"]
    /\ deployed' = d

\* One compare-and-set: deploy it if it is deployable now.
Deploy(d) ==
    /\ ~Naive
    /\ asked[d] = "idle"
    /\ IF Deployable
       THEN Make(d)
       ELSE /\ asked' = [asked EXCEPT ![d] = "refused"]
            /\ UNCHANGED <<deployed, build>>
    /\ UNCHANGED <<project, archive, record, hour, day, sweeping>>

\* Naive: read it as deployable, then later write it as deployed by this request, whatever happened between.
Read(d) ==
    /\ Naive
    /\ asked[d] = "idle"
    /\ asked' = [asked EXCEPT ![d] = IF Deployable THEN "read" ELSE "refused"]
    /\ UNCHANGED <<project, archive, record, deployed, build, hour, day, sweeping>>

Write(d) ==
    /\ Naive
    /\ asked[d] = "read"
    /\ Make(d)
    /\ UNCHANGED <<project, archive, record, hour, day, sweeping>>

Fetch(d) ==
    /\ build[d] = "queued"
    /\ build' = [build EXCEPT ![d] = IF archive = "whole" THEN "fetched" ELSE "lost"]
    /\ UNCHANGED <<project, archive, record, deployed, asked, hour, day, sweeping>>

\* The build is over: its archive goes, then its record (here, at once; the sweep finishes what a failure leaves).
End(d) ==
    /\ build[d] = "fetched"
    /\ build' = [build EXCEPT ![d] = "ended"]
    /\ archive' = "gone"
    /\ record' = "gone"
    /\ UNCHANGED <<project, deployed, asked, hour, day, sweeping>>

Stale == (deployed = None /\ hour) \/ (deployed # None /\ day)

\* The sweep's first step, on a kept record that is stale: the archive (its removal may fail, which changes nothing
\* and ends the pass), or, Unordered, the record.
SweepStart ==
    /\ sweeping = "no"
    /\ record = "kept"
    /\ Stale
    /\ IF Unordered
       THEN /\ record' = "gone"
            /\ sweeping' = "archive"
            /\ UNCHANGED archive
       ELSE /\ archive' = (IF archive = "whole" THEN "gone" ELSE archive)
            /\ sweeping' = "record"
            /\ UNCHANGED record
    /\ UNCHANGED <<project, deployed, asked, build, hour, day>>

\* The second step fails (the bucket or the database is down): the pass ends, and a later pass starts again.
SweepFails ==
    /\ sweeping # "no"
    /\ sweeping' = "no"
    /\ UNCHANGED <<project, archive, record, deployed, asked, build, hour, day>>

SweepEnd ==
    /\ \/ /\ sweeping = "record"
          /\ record' = "gone"
          /\ UNCHANGED archive
       \/ /\ sweeping = "archive"
          /\ archive' = (IF archive = "whole" THEN "gone" ELSE archive)
          /\ UNCHANGED record
    /\ sweeping' = "no"
    /\ UNCHANGED <<project, deployed, asked, build, hour, day>>

\* The project is deleted: nothing of it is deployed or built from here on, whatever its server does with a build it
\* holds. What has arrived goes from the bucket at once, as far as the bucket answers. The record stays, as of an upload
\* nobody deployed, since the URL may still take an archive: the sweep finds it once its hour has passed. Forgetful, it
\* goes with the project's other rows.
DeleteProject ==
    /\ project = "there"
    /\ project' = "gone"
    /\ deployed' = None
    /\ build' = [d \in Deploys |-> IF build[d] \in {"queued", "fetched"} THEN "ended" ELSE build[d]]
    /\ IF Forgetful
       THEN /\ record' = "gone"
            /\ UNCHANGED archive
       ELSE /\ archive' \in (IF archive = "whole" THEN {"whole", "gone"} ELSE {archive})
            /\ UNCHANGED record
    /\ UNCHANGED <<asked, hour, day, sweeping>>

Next ==
    \/ Send \/ Tick \/ DeleteProject
    \/ \E d \in Deploys : Deploy(d) \/ Read(d) \/ Write(d) \/ Fetch(d) \/ End(d)
    \/ SweepStart \/ SweepFails \/ SweepEnd

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* What must hold. *)

\* One upload is one deploy: never two revisions made from it.
OneDeploy == Cardinality({d \in Deploys : asked[d] = "made"}) <= 1

\* A build finds its archive, unless its build never ended within a day, which the sweep then ends for it.
BuildFindsItsArchive == \A d \in Deploys : build[d] = "lost" => day

\* Nothing is left behind with nothing to find it by: once the record is gone, so is the archive (or it was never
\* sent), unless the sweep is still between its two steps.
NothingLeaks == (record = "gone" /\ sweeping = "no") => archive # "whole"
=============================================================================
