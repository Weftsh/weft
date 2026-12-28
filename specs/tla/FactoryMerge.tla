---------------------------- MODULE FactoryMerge ----------------------------
(***************************************************************************)
(* The merger looks at one pull request and merges it                      *)
(* (tools/factory/merge.py), while others push to it and merge other pull  *)
(* requests. Each call to GitHub is a step of its own.                     *)
(*                                                                         *)
(* It reads which commit is the newest, then where main is, then what      *)
(* there is to know of the commit:                                         *)
(* CI, the verdicts, the files. Some of that is asked by the pull          *)
(* request's number and not by the commit, so after a push in between it   *)
(* is about the newer one. When all of it says yes it asks GitHub to merge *)
(* and names the commit it read first. GitHub refuses that when the pull   *)
(* request's newest commit is another one by then, and the merger looks    *)
(* again.                                                                  *)
(*                                                                         *)
(* A commit may merge once CI, QA and the reviewer passed it, which        *)
(* happens some time after its push or never. A push cancels the CI of the *)
(* commits before it, which reads as failed, and a failed CI may be run    *)
(* again.                                                                  *)
(*                                                                         *)
(* When only CI is missing, the merger waits and asks for nothing but the  *)
(* CI of the commit it saw. Once that has ended, whichever way, or after   *)
(* about ten minutes, it looks at everything again.                        *)
(*                                                                         *)
(* CI ran on the commit joined with main as it was at the push, also when  *)
(* it is run again. When main has moved since and nothing else stands in   *)
(* the way, the merger runs commands on the two joined as they are now.    *)
(* These pass, or they fail or do not end in their time. Once they passed  *)
(* it looks at everything again, and merges when main is still where they  *)
(* saw it. If not it runs them once more, and no third time: the script    *)
(* ends, and is run again. It also ends when their time no longer fits.    *)
(*                                                                         *)
(* The pull request may stand on another one: its base is that one's       *)
(* branch, and GitHub may hold both in a stack. GitHub refuses to merge    *)
(* one in a stack by the call that names a commit, and the call it has for *)
(* those merges what is below as well, passed or not. So the merger takes  *)
(* the stack apart first, which is one call and moves no base, and looks   *)
(* again. While the lower one is not merged, the merger lets go of this    *)
(* one. Once it is, that one's run takes this one's label off and puts it  *)
(* on again, in two calls, which starts this one's merger, and that makes  *)
(* main its base. A run that finds the label off, as one that was ended    *)
(* between the two leaves it, puts it on. A CI that ran before that joined *)
(* the commit with the other branch and saw no main, so the commands have  *)
(* to run. A run of the script may be ended at any step.                   *)
(*                                                                         *)
(* What is left: main can still move between the merger's last look and    *)
(* the merge. GitHub holds a merge to the pull request's commit, and not   *)
(* to main's.                                                              *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "unnamed" merges        *)
(* without naming the commit, "once" does not look again after GitHub      *)
(* refused, and "stale" merges when the CI it waited for passed, on what   *)
(* the look before the wait said of the rest. "blind" never asks whether   *)
(* main moved, and "hasty" merges right after the commands, without a new  *)
(* look. "unaware" does not ask whether it is in a stack. "whole" merges   *)
(* the stack as one. "trusting" takes a CI that saw another branch for one *)
(* that saw main. "silent" starts nobody once the lower one is merged.     *)
(* "forgetful" leaves the label off when a run was ended with it off.      *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Commits,    \* how many commits the pull request gets at most, the first one included
    Stops,      \* how often stop-all is opened at most
    Moves,      \* how many other pull requests are merged at most
    Upper,      \* whether it stands on another pull request, in a stack with it
    Stackings,  \* how often somebody puts it in a stack again at most
    Ends,       \* how many runs of the script are ended from outside at most
    Mode

VARIABLES
    head,       \* the pull request's newest commit, numbered in the order of the pushes
    ci,         \* of each commit: "runs", "passed" or "failed"
    ok,         \* the commits that QA and the reviewer passed
    stop,       \* whether an issue with stop-all is open, or a label on the pull request says it is another agent's
    stops,      \* how often one was opened
    tip,        \* where main is: how many others were merged
    joined,     \* of each commit: the main its CI was joined with, or Other
    merger,     \* where the merger is: "look", "read", "ask", "wait", "run", "merge" or "over"
    saw,        \* the commit it read as the newest, or 0
    onto,       \* the main it read after that
    held,       \* the commit and the main whose join the commands passed in this run of the script, or None
    runs,       \* how often this run of the script started the commands
    late,       \* whether this run of the script waited for CI, so that the commands may no longer fit
    clear,      \* whether no stop was there when GitHub last answered the merger, the merge itself left out, or when
                \* the commands ended, if that was later
    main,       \* the commit that main got, or 0
    base,       \* the pull request's base: "main", or "lower", the branch of the one it stands on
    lower,      \* whether that one is merged, by its own merger and its own verdicts
    label,      \* this one's label since: "on" as it was, "off", or "again" once it was put on, which starts its merger
    telling,    \* whether the run that took it off still goes on
    stack,      \* whether GitHub holds it in a stack
    stacked,    \* how often somebody put it in one again
    on,         \* the base, the stack and whether it has its label, which the merger read with the newest commit
    ended       \* how many runs were ended from outside, those of the lower one's merger too

pull == <<head, ci, joined>>
script == <<held, runs, late>>
under == <<base, lower, label, telling, stack, stacked, on, ended>>
vars == <<pull, ok, stop, stops, tip, merger, saw, onto, script, clear, main, under>>

None == <<0, 0>>

(* What the merger holds of the base, the stack and the label between two looks: each look reads them again. *)
Nothing == [base |-> "main", stack |-> FALSE, label |-> TRUE]

(* What a CI saw that joined the commit with another branch than main. *)
Other == Moves + 1

May(c) == ci[c] = "passed" /\ c \in ok

(* The commit joined with that main passed, by CI or by the commands. *)
Passed(c, m) == (ci[c] = "passed" /\ joined[c] = m) \/ held = <<c, m>>

TypeOK ==
    /\ head \in 1..Commits
    /\ ci \in [1..Commits -> {"runs", "passed", "failed"}]
    /\ ok \subseteq 1..Commits
    /\ stop \in BOOLEAN
    /\ stops \in 0..Stops
    /\ tip \in 0..Moves
    /\ joined \in [1..Commits -> 0..Other]
    /\ merger \in {"look", "read", "ask", "wait", "run", "merge", "over", "unstack", "rebase", "gone"}
    /\ saw \in 0..Commits
    /\ onto \in 0..Moves
    /\ held \in {None} \cup ((1..Commits) \X (0..Moves))
    /\ runs \in 0..2
    /\ late \in BOOLEAN
    /\ clear \in BOOLEAN
    /\ main \in 0..Commits
    /\ base \in {"main", "lower"}
    /\ {lower, telling, stack} \subseteq BOOLEAN
    /\ label \in {"on", "off", "again"}
    /\ stacked \in 0..Stackings
    /\ on \in [base: {"main", "lower"}, stack: BOOLEAN, label: BOOLEAN]
    /\ ended \in 0..Ends

Init ==
    /\ head = 1
    /\ ci = [c \in 1..Commits |-> "runs"]
    /\ ok = {}
    /\ stop = FALSE
    /\ stops = 0
    /\ tip = 0
    /\ joined = [c \in 1..Commits |-> IF Upper THEN Other ELSE 0]
    /\ merger = "look"
    /\ saw = 0
    /\ onto = 0
    /\ held = None
    /\ runs = 0
    /\ late = FALSE
    /\ clear = FALSE
    /\ main = 0
    /\ base = IF Upper THEN "lower" ELSE "main"
    /\ lower = ~Upper
    /\ label = "on"
    /\ telling = FALSE
    /\ stack = Upper
    /\ stacked = 0
    /\ on = Nothing
    /\ ended = 0

(* What others do. *)

Push ==
    /\ main = 0
    /\ head < Commits
    /\ head' = head + 1
    /\ joined' = [joined EXCEPT ![head'] = IF base = "main" THEN tip ELSE Other]
    /\ UNCHANGED <<ci, ok, stop, stops, tip, merger, saw, onto, script, clear, main, under>>

(* CI ends, or is run again after it failed: with the main it had. *)
Run(c) ==
    /\ main = 0
    /\ c <= head
    /\ \/ ci[c] = "runs" /\ \E end \in {"passed", "failed"}: ci' = [ci EXCEPT ![c] = end]
       \/ ci[c] = "failed" /\ ci' = [ci EXCEPT ![c] = "runs"]
    /\ UNCHANGED <<head, joined, ok, stop, stops, tip, merger, saw, onto, script, clear, main, under>>

Pass ==
    /\ main = 0
    /\ ok' = ok \cup {head}
    /\ UNCHANGED <<pull, stop, stops, tip, merger, saw, onto, script, clear, main, under>>

Open ==
    /\ ~stop
    /\ stops < Stops
    /\ stop' = TRUE
    /\ stops' = stops + 1
    /\ UNCHANGED <<pull, ok, tip, merger, saw, onto, script, clear, main, under>>

Close ==
    /\ stop
    /\ stop' = FALSE
    /\ UNCHANGED <<pull, ok, stops, tip, merger, saw, onto, script, clear, main, under>>

(* Another pull request is merged. *)
Move ==
    /\ main = 0
    /\ tip < Moves
    /\ tip' = tip + 1
    /\ UNCHANGED <<pull, ok, stop, stops, merger, saw, onto, script, clear, main, under>>

(* The lower one is merged, by a run of its own. Where main is then says nothing new here: no CI saw it yet, and the
   merger reads it after the base. *)
Lower ==
    /\ ~lower
    /\ lower' = TRUE
    /\ UNCHANGED <<pull, ok, stop, stops, tip, merger, saw, onto, script, clear, main, base, label, telling, stack, stacked, on, ended>>

(* That run then takes this one's label off, or the next one does when it was ended before. *)
TakeOff ==
    /\ Mode # "silent"
    /\ lower /\ label = "on" /\ Upper
    /\ label' = "off"
    /\ telling' = TRUE
    /\ UNCHANGED <<pull, ok, stop, stops, tip, merger, saw, onto, script, clear, main, base, lower, stack, stacked, on, ended>>

(* And puts it on again. When it was ended in between, the next one finds the label off and does. *)
PutOn ==
    /\ label = "off"
    /\ telling \/ Mode # "forgetful"
    /\ label' = "again"
    /\ telling' = FALSE
    /\ UNCHANGED <<pull, ok, stop, stops, tip, merger, saw, onto, script, clear, main, base, lower, stack, stacked, on, ended>>

(* It is ended in between, or GitHub does not take the second call. *)
EndLower ==
    /\ telling
    /\ ended < Ends
    /\ ended' = ended + 1
    /\ telling' = FALSE
    /\ UNCHANGED <<pull, ok, stop, stops, tip, merger, saw, onto, script, clear, main, base, lower, label, stack, stacked, on>>

(* GitHub makes main the base when somebody deletes the merged branch, and a person can. *)
Retarget ==
    /\ lower /\ base = "lower" /\ main = 0
    /\ base' = "main"
    /\ UNCHANGED <<pull, ok, stop, stops, tip, merger, saw, onto, script, clear, main, lower, label, telling, stack, stacked, on, ended>>

Stack ==
    /\ main = 0 /\ ~stack
    /\ stacked < Stackings
    /\ stack' = TRUE
    /\ stacked' = stacked + 1
    /\ UNCHANGED <<pull, ok, stop, stops, tip, merger, saw, onto, script, clear, main, base, lower, label, telling, on, ended>>

(* What the merger does. What it hands on, repairs or stops at comes back to it in the end: it looks again. *)

(* This run of the script ends, and the next one begins. *)
Again ==
    /\ merger' = "look"
    /\ held' = None
    /\ runs' = 0
    /\ late' = FALSE

(* A run is ended from outside, whatever it was doing. *)
End ==
    /\ merger \notin {"look", "over", "gone"}
    /\ ended < Ends
    /\ ended' = ended + 1
    /\ Again
    /\ on' = Nothing
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, clear, main, base, lower, label, telling, stack, stacked>>

(* The newest commit, the base, the stack and the label come in one answer. *)
Look ==
    /\ merger = "look"
    /\ saw' = head
    /\ on' = [base |-> base, stack |-> stack, label |-> label # "off"]
    /\ merger' = "read"
    /\ UNCHANGED <<pull, ok, stop, stops, tip, onto, script, clear, main, base, lower, label, telling, stack, stacked, ended>>

Read ==
    /\ merger = "read"
    /\ onto' = tip
    /\ merger' = "ask"
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, script, clear, main, under>>

(* CI is asked for by the commit, the verdicts by the pull request. *)
Ask ==
    /\ merger = "ask"
    /\ \E about \in {saw, head}:
        IF ~on.label THEN merger' = "gone" /\ UNCHANGED script
        ELSE IF stop \/ about \notin ok THEN Again
        ELSE IF on.base = "lower" /\ Mode # "whole" THEN
            /\ merger' = IF ~lower THEN "gone" ELSE IF on.stack THEN "unstack" ELSE "rebase"
            /\ UNCHANGED script
        ELSE IF ci[saw] = "failed" THEN Again
        ELSE IF ci[saw] = "runs" THEN merger' = "wait" /\ UNCHANGED script
        ELSE IF on.stack /\ Mode \notin {"unaware", "whole"} THEN merger' = "unstack" /\ UNCHANGED script
        ELSE IF Passed(saw, onto) \/ Mode = "blind" \/ (Mode = "trusting" /\ joined[saw] = Other) THEN merger' = "merge" /\ UNCHANGED script
        ELSE \/ runs < 2 /\ merger' = "run" /\ UNCHANGED script
             \/ (runs > 0 \/ late) /\ Again
    /\ clear' = ~stop
    /\ on' = Nothing
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, main, base, lower, label, telling, stack, stacked, ended>>

(* An answer that CI still runs changes nothing, so it is no step here. *)
Hear ==
    /\ merger = "wait"
    /\ ci[saw] # "runs"
    /\ merger' = IF Mode = "stale" /\ ci[saw] = "passed" THEN "merge" ELSE "look"
    /\ late' = TRUE
    /\ clear' = ~stop
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, held, runs, main, under>>

(* The ten minutes are over: nothing is merged, and the merger runs the script again. *)
GiveUp ==
    /\ merger = "wait"
    /\ Again
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, clear, main, under>>

(* The commands on the commit it saw, joined with the main it read. *)
Good ==
    /\ merger = "run"
    /\ held' = <<saw, onto>>
    /\ runs' = runs + 1
    /\ merger' = IF Mode = "hasty" THEN "merge" ELSE "look"
    /\ clear' = ~stop
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, late, main, under>>

(* They failed, or did not end in their time. *)
Bad ==
    /\ merger = "run"
    /\ Again
    /\ clear' = ~stop
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, main, under>>

(* The stack is taken apart. No base changes. *)
Unstack ==
    /\ merger = "unstack"
    /\ stack' = FALSE
    /\ merger' = "look"
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, script, clear, main, base, lower, label, telling, stacked, on, ended>>

Rebase ==
    /\ merger = "rebase"
    /\ base' = "main"
    /\ merger' = "look"
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, script, clear, main, lower, label, telling, stack, stacked, on, ended>>

(* It let go while the lower one was not merged, or while its label was off, and is started again. *)
Started ==
    /\ merger = "gone"
    /\ label = "again"
    /\ Again
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, clear, main, under>>

(* GitHub refuses this for one in a stack, whatever the commit. Asking again changes nothing, so the run ends. *)
Merge ==
    /\ merger = "merge"
    /\ stack => Mode = "whole"
    /\ IF Mode = "unnamed" \/ head = saw
        THEN main' = head /\ merger' = "over"
        ELSE main' = main /\ merger' = (IF Mode = "once" THEN "over" ELSE "look")
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, script, clear, under>>

Refused ==
    /\ merger = "merge"
    /\ stack /\ Mode # "whole"
    /\ Again
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, clear, main, under>>

Next ==
    \/ Push \/ Pass \/ Open \/ Close \/ Move
    \/ \E c \in 1..Commits: Run(c)
    \/ Lower \/ TakeOff \/ PutOn \/ EndLower \/ Retarget \/ Stack \/ End
    \/ Look \/ Read \/ Ask \/ Hear \/ GiveUp \/ Good \/ Bad \/ Merge \/ Refused
    \/ Unstack \/ Rebase \/ Started

(* Only the merger has to go on: a push, an end of CI, a verdict, a stop-all or another merge may come or not. The commands
   may fail or hang any number of times. That a join passes means that they pass on it in the end. *)
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Look) /\ WF_vars(Read) /\ WF_vars(Ask) /\ WF_vars(Hear) /\ WF_vars(GiveUp) /\ WF_vars(Merge)
    /\ WF_vars(Good \/ Bad) /\ SF_vars(Good)
    /\ WF_vars(Refused) /\ WF_vars(Unstack) /\ WF_vars(Rebase) /\ WF_vars(Started)
    /\ WF_vars(TakeOff) /\ WF_vars(PutOn)

(* What must never happen: main gets another commit than the one looked at and allowed. *)
OnlyWhatItLookedAt == main # 0 => main = saw /\ May(main)

(* What goes in passed, by CI or by the commands, joined with the main that the merger's last look saw. *)
OnlyWhatPassedJoined == main # 0 => Passed(main, onto)

(* Nor does it get one past a stop that was there at the merger's last question: one that came during the wait, or while
   the commands ran, counts. *)
NeverPastAStop == main # 0 => clear

(* It takes nothing in with it: the one it stands on was merged before, by its own merger. *)
OnlyItself == main # 0 => lower

(* What must happen in the end: one that may merge, and whose join with main passes, is merged once both stop changing,
   while no stop-all is open and the one it stands on is merged. *)
Merged == ~<>[](main = 0 /\ May(head) /\ ~stop /\ lower)
=============================================================================
