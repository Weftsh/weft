------------------------------ MODULE EdgeAsked ------------------------------
(***************************************************************************)
(* The address a provider makes for a team's edge (decision 0086), from    *)
(* the moment it is asked for: the provider bills it until an edge holds   *)
(* it or it is given back, whatever happens in between.                    *)
(*                                                                         *)
(* Turning edge mode on asks the provider for an address, routes it and    *)
(* records the edge. The provider may make the address and its answer be   *)
(* lost, or make it a while after the call was given up; it may refuse to  *)
(* route it, or to take it back; the store may record the edge and its     *)
(* answer be lost; and the control plane may stop, or its caller hang up,  *)
(* at any moment. The edge's own pass looks at what was asked for and no   *)
(* edge holds. So does connecting another account in this one's place,     *)
(* which leaves what stands here: the last look with its token, whoever    *)
(* asked being told of an address that may still be made or is not taken   *)
(* back.                                                                   *)
(*                                                                         *)
(* An account may also be connected with nothing left behind, its new      *)
(* token checked against what Weft made. An address whose answer was lost  *)
(* has no id to check it against, so nobody can say whether it is the same *)
(* account: a look that finds no such address there proves nothing, and    *)
(* the team is told that it may be in another.                             *)
(*                                                                         *)
(* The provider and the store cannot be written in one step. So that Weft  *)
(* gives an address back is kept before the provider is asked to, and that *)
(* the account is left before it is: a look that no longer finds the       *)
(* address then knows whose doing it was, and one whose token is another   *)
(* account's asks nothing with it. Each entry may fail to be written, and  *)
(* the control plane may stop, between any two of these steps. So the mark *)
(* of a leaving is no proof that the account was left: who reads it looks  *)
(* whether that account is still there, and then goes on as if Weft had    *)
(* been about to give the address back. Which account is there is known by *)
(* when it was connected, and connecting the same one again makes that     *)
(* anew: what was read beside it is written back first.                    *)
(*                                                                         *)
(* Mode "correct": what is asked for is kept before the provider is asked, *)
(* and forgotten only once an edge holds the address or the provider no    *)
(* longer has it; the pass looks under the edge lock, and takes a lost     *)
(* answer for an address never made only once the call can act no more.    *)
(* "unrecorded": nothing is kept, and a refusal after the address was made *)
(* gives it back once. "hasty": a lost answer is taken for an address      *)
(* never made at once. "unlocked": the pass looks while edge mode is being *)
(* turned on. "blind": it gives back what was asked for without reading    *)
(* the edge. "leaving": connecting another account does. "untold": that    *)
(* an address is being given back is not kept. "another": that its account *)
(* was left is not, and the pass looks for it in the next one. "late": it  *)
(* is kept only once the account was left. "trusting": the mark is taken   *)
(* at its word, though the account may never have been left. "unwritten":  *)
(* connecting the same account again does not write back what was read     *)
(* beside it before. "undated": the mark keeps the time the address was    *)
(* asked for, which may be before the account was last connected.          *)
(* "elsewhere": an address that the account connected since does not show  *)
(* is taken for one never made.                                            *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Faults      \* how many calls may go wrong, and how often the control plane may stop

VARIABLES
    pc,         \* turning edge mode on: "idle", "ask", "start", "clean", "done"
    kept,       \* what was asked for is kept
    known,      \* with the provider's id for the address
    address,    \* at the provider: "none", "coming" (a call given up may still make it), "made" or "gone"
    edge,       \* an edge is recorded with the address
    told,       \* the team was told of an address Weft can look for no more
    wondered,   \* the team was told that the address may be in another account than the one Weft looked in
    giving,     \* kept with what was asked for: "no", "asked" (the provider is about to be asked to take the address
                \* back, or was), "left" (its account was, or is about to be) or "given" (the provider answered)
    at,         \* a pass or a leaving under way: "no", "ask" and "tell", or "leave", "mark", "last", "gave" and "still";
                \* both, "doubt"; and "renew", an account connected with nothing left behind
    before,     \* what `giving` was read as when a leaving began
    account,    \* the account the address was asked of is the one Weft holds a token for
    again,      \* an account was connected, this one or another, or none is, later than the time kept with what was
                \* asked for
    lastly,     \* of a leaving under way: its token is the one of the account the address was asked of
    since,      \* of a leaving under way: what `again` was as it began
    gave,       \* the provider took the address back from a look, or from a clean-up nobody had the answer of
    said,       \* an entry says that Weft gave it back
    answered,   \* the provider answered, the entry could not be written, and nothing else went wrong
    faults

words == <<told, wondered>>
leaving == <<before, lastly, since>>
looks == <<giving, at, leaving, account, again, gave, said, answered>>
vars == <<pc, kept, known, address, edge, words, looks, faults>>

Init ==
    /\ pc = "idle" /\ kept = FALSE /\ known = FALSE
    /\ address = "none" /\ edge = FALSE /\ told = FALSE /\ wondered = FALSE /\ faults = Faults
    /\ giving = "no" /\ at = "no" /\ before = "no" /\ account = TRUE /\ again = FALSE /\ gave = FALSE /\ said = FALSE
    /\ answered = FALSE /\ lastly = FALSE /\ since = FALSE

Keeps == Mode # "unrecorded"

\* What is kept before the provider is asked to take the address back.
Asked == IF Mode \in {"unrecorded", "untold"} THEN giving ELSE "asked"

\* What a look or a leaving reads of it: an account that is still there was not left, whatever was marked before a
\* leaving that got no further. One connected since then cannot be told from another.
Read == IF giving = "left" /\ ~again /\ Mode # "trusting" THEN "asked" ELSE giving

\* The account that is there now may be another than the one the address was asked of, and there is no id to tell: it was
\* connected since, or a leaving that got no further put its own time in the place of the one that would say so.
Doubted(read, connected) == ~known /\ (read = "asked" \/ connected) /\ Mode # "elsewhere"

Goes == UNCHANGED faults
Wrong == faults > 0 /\ faults' = faults - 1

-----------------------------------------------------------------------------
(* Turning edge mode on, under the team's edge lock *)

Begin ==
    /\ pc = "idle" /\ pc' = "ask"
    /\ kept' = Keeps
    /\ UNCHANGED <<known, address, edge, words, looks, faults>>

Made ==
    /\ pc = "ask" /\ Goes
    /\ address' = "made" /\ pc' = "start" /\ known' = Keeps
    /\ UNCHANGED <<kept, edge, words, looks>>

\* The provider would not make one.
Refused ==
    /\ pc = "ask" /\ Wrong
    /\ pc' = "done" /\ kept' = FALSE
    /\ UNCHANGED <<known, address, edge, words, looks>>

AnswerLost ==
    /\ pc = "ask" /\ Wrong
    /\ address' \in {"none", "coming", "made"}
    /\ pc' = "done"
    /\ UNCHANGED <<kept, known, edge, words, looks>>

Started ==
    /\ pc = "start" /\ Goes
    /\ edge' = TRUE /\ pc' = "done" /\ kept' = FALSE
    /\ UNCHANGED <<known, address, words, looks>>

\* The provider would not route it, or a server it would name left: the address is to be given back.
NotStarted ==
    /\ pc = "start" /\ Wrong
    /\ pc' = "clean"
    /\ UNCHANGED <<kept, known, address, edge, words, looks>>

\* The store recorded the edge, or did not, and its answer was lost.
StoreLost ==
    /\ pc = "start" /\ Wrong
    /\ edge' \in BOOLEAN
    /\ pc' = IF Keeps THEN "done" ELSE "clean"
    /\ UNCHANGED <<kept, known, address, words, looks>>

\* Whoever asked has the answer.
Clean ==
    /\ pc = "clean" /\ Goes
    /\ address' = "gone" /\ kept' = FALSE /\ pc' = "done"
    /\ UNCHANGED <<known, edge, words, looks>>

\* The provider does not take it back, or does and its answer is lost: whoever asked is told that it may still be there.
NotCleaned ==
    /\ pc = "clean" /\ Wrong
    /\ pc' = "done" /\ giving' = Asked
    /\ \/ UNCHANGED <<address, gave>>
       \/ address' = "gone" /\ gave' = Keeps
    /\ UNCHANGED <<kept, known, edge, words, at, leaving, account, again, said, answered>>

Stops ==
    /\ pc \in {"ask", "start", "clean"} /\ Wrong
    /\ pc' = "done"
    /\ UNCHANGED <<kept, known, address, edge, words, looks>>

-----------------------------------------------------------------------------
\* The call that was given up acts after all, or does not.
Lands ==
    /\ address = "coming"
    /\ address' \in {"none", "made"}
    /\ UNCHANGED <<pc, kept, known, edge, words, looks, faults>>

-----------------------------------------------------------------------------
(* The edge's pass, under the team's edge lock, which turning edge mode on holds until it is done *)

Look(from, to) == at = from /\ at' = to

Forgets == kept' = FALSE /\ UNCHANGED giving

\* What the pass reads and finds, up to what it writes before it asks the provider to take the address back. That write
\* may fail, which leaves everything as it was: the next pass.
Pass ==
    /\ kept /\ at = "no"
    /\ pc = "done" \/ Mode = "unlocked"
    /\ address # "coming" \/ Mode = "hasty" \/ Read \in {"left", "given"}
    /\ CASE edge /\ Mode # "blind" -> Forgets /\ at' = "no" /\ UNCHANGED known
         [] Read = "given" -> at' = "tell" /\ UNCHANGED <<kept, known, giving>>
         [] Read = "left" -> at' = "still" /\ UNCHANGED <<kept, known, giving>>
         [] OTHER ->
              IF account /\ address = "made"
              THEN at' = "ask" /\ giving' = Asked /\ known' = (known \/ Mode # "untold") /\ UNCHANGED kept
              \* The provider has no such address, or it is another account's token that does not see it.
              ELSE IF Doubted(Read, again) THEN at' = "doubt" /\ UNCHANGED <<kept, known, giving>>
              ELSE IF Read = "asked" /\ known
              THEN at' = "tell" /\ UNCHANGED <<kept, known, giving>>
              ELSE Forgets /\ at' = "no" /\ UNCHANGED known
    /\ UNCHANGED <<pc, address, edge, words, leaving, account, again, gave, said, answered, faults>>

GivesBack ==
    /\ Look("ask", "tell") /\ Goes
    /\ address' = "gone" /\ gave' = TRUE
    /\ UNCHANGED <<pc, kept, known, edge, words, giving, leaving, account, again, said, answered>>

\* The provider does not take it back, or does and its answer is lost.
NotGivenBack ==
    /\ Look("ask", "no") /\ Wrong
    /\ \/ UNCHANGED <<address, gave>>
       \/ address' = "gone" /\ gave' = TRUE
    /\ UNCHANGED <<pc, kept, known, edge, words, giving, leaving, account, again, said, answered>>

\* The entry that Weft gave it back, of a pass or of a leaving, and what was asked for is forgotten.
Says ==
    /\ at \in {"tell", "gave"} /\ at' = "no" /\ Goes
    /\ said' = TRUE /\ kept' = FALSE
    /\ UNCHANGED <<pc, known, address, edge, words, giving, leaving, account, again, gave, answered>>

\* It cannot be written. That the provider answered was kept right before; a stop ahead of that is `Interrupted`.
SaysNot ==
    /\ at \in {"tell", "gave"} /\ at' = "no" /\ Wrong
    /\ giving' = IF Mode = "untold" THEN giving ELSE "given"
    /\ answered' = TRUE
    /\ UNCHANGED <<pc, kept, known, address, edge, words, leaving, account, again, gave, said>>

-----------------------------------------------------------------------------
(* An account connected with nothing left behind, this one again or another, under the same lock *)

\* What was read of the address is written back first. That write may fail, which leaves everything as it was.
Renew ==
    /\ kept /\ pc = "done"
    /\ Look("no", "renew")
    /\ giving' = IF Read \in {"no", "asked"} /\ Mode # "unwritten" THEN Read ELSE giving
    /\ UNCHANGED <<pc, kept, known, address, edge, words, leaving, account, again, gave, said, answered, faults>>

\* A token that does not see an address whose id Weft has is refused, which is `Interrupted`.
Renewed ==
    /\ Look("renew", "no")
    /\ again' = TRUE
    /\ account' \in {account} \cup (IF known /\ address = "made" THEN {} ELSE {FALSE})
    /\ UNCHANGED <<pc, kept, known, address, edge, words, giving, leaving, gave, said, answered, faults>>

-----------------------------------------------------------------------------
(* Another account connected in this one's place, or this one disconnected, under the same lock *)

Leaves == IF giving = "given" \/ Mode \in {"another", "untold"} THEN giving ELSE "left"

\* The mark is kept with the time it is written, which is later than any the account was connected at.
Leave ==
    /\ kept /\ pc = "done"
    /\ Look("no", "leave")
    /\ before' = Read /\ lastly' = account /\ since' = again
    /\ giving' = IF Mode = "late" THEN giving ELSE Leaves
    /\ again' = (again /\ (Read \in {"left", "given"} \/ Mode = "undated"))
    /\ UNCHANGED <<pc, kept, known, address, edge, words, account, gave, said, answered, faults>>

\* The account is kept after all: it has servers, or the store refuses.
Stays ==
    /\ Look("leave", "no") /\ Wrong
    /\ giving' = before /\ again' = since
    /\ UNCHANGED <<pc, kept, known, address, edge, words, leaving, account, gave, said, answered>>

Left ==
    /\ Look("leave", IF Mode = "late" THEN "mark" ELSE "last")
    /\ account' = FALSE /\ again' = TRUE
    /\ UNCHANGED <<pc, kept, known, address, edge, words, giving, leaving, gave, said, answered, faults>>

MarkedLate ==
    /\ Look("mark", "last")
    /\ giving' = Leaves
    /\ UNCHANGED <<pc, kept, known, address, edge, words, leaving, account, again, gave, said, answered, faults>>

\* The last look, with the token of the account that was left, which may not be the one the address was asked of. What an
\* edge holds is its own to give back.
LastLook ==
    /\ at = "last" /\ Goes
    /\ CASE edge /\ Mode # "leaving" -> kept' = FALSE /\ at' = "no" /\ UNCHANGED <<address, gave>>
         [] giving = "given" -> at' = "gave" /\ UNCHANGED <<kept, address, gave>>
         \* A leaving before this one is taken to have been the last with its token: "trusting" comes here, and an
         \* address whose answer was lost, once its account was connected again.
         [] before = "left" -> at' = "still" /\ UNCHANGED <<kept, address, gave>>
         [] lastly /\ address = "made" -> address' = "gone" /\ gave' = TRUE /\ at' = "gave" /\ UNCHANGED kept
         [] Doubted(before, since) -> at' = "doubt" /\ UNCHANGED <<kept, address, gave>>
         [] address = "coming" -> at' = "still" /\ UNCHANGED <<kept, address, gave>>
         [] address = "gone" /\ before = "asked" -> at' = "gave" /\ UNCHANGED <<kept, address, gave>>
         [] OTHER -> kept' = FALSE /\ at' = "no" /\ UNCHANGED <<address, gave>>
    /\ UNCHANGED <<pc, known, edge, words, giving, leaving, account, again, said, answered>>

\* The provider does not take it back, or does and its answer is lost.
NotTakenBack ==
    /\ Look("last", "still") /\ Wrong
    /\ ~edge /\ giving # "given" /\ before # "left"
    /\ \/ UNCHANGED <<address, gave>>
       \/ lastly /\ address = "made" /\ address' = "gone" /\ gave' = TRUE
    /\ UNCHANGED <<pc, kept, known, edge, words, giving, leaving, account, again, said, answered>>

\* The entry that the address may still be there, and where to delete it. One that cannot be written is `Interrupted`.
Tells ==
    /\ Look("still", "no") /\ Goes
    /\ told' = TRUE /\ kept' = FALSE
    /\ UNCHANGED <<pc, known, address, edge, wondered, giving, leaving, account, again, gave, said, answered>>

\* The entry that the address may be in another account than the one Weft looked in.
Wonders ==
    /\ Look("doubt", "no") /\ Goes
    /\ wondered' = TRUE /\ kept' = FALSE
    /\ UNCHANGED <<pc, known, address, edge, told, giving, leaving, account, again, gave, said, answered>>

\* The control plane stops between any two steps of a look, or the store refuses the next.
Interrupted ==
    /\ at # "no" /\ at' = "no" /\ Wrong
    /\ UNCHANGED <<pc, kept, known, address, edge, words, giving, leaving, account, again, gave, said, answered>>

Looking ==
    \/ GivesBack \/ NotGivenBack \/ Says \/ SaysNot \/ Stays \/ Left \/ MarkedLate \/ LastLook \/ NotTakenBack
    \/ Tells \/ Wonders \/ Renewed \/ Interrupted

Next ==
    \/ Begin \/ Made \/ Refused \/ AnswerLost \/ Started \/ NotStarted \/ StoreLost \/ Clean \/ NotCleaned
    \/ Stops \/ Lands \/ Pass \/ Renew \/ Leave \/ Looking

\* An account may be connected again without end: the pass has its turn at the lock all the same.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Lands) /\ SF_vars(Pass) /\ WF_vars(Looking) /\ WF_vars(Made \/ Started \/ Clean)

-----------------------------------------------------------------------------
TypeOK ==
    /\ pc \in {"idle", "ask", "start", "clean", "done"}
    /\ address \in {"none", "coming", "made", "gone"}
    /\ {giving, before} \subseteq {"no", "asked", "left", "given"}
    /\ at \in {"no", "ask", "tell", "leave", "mark", "last", "gave", "still", "doubt", "renew"}
    /\ {kept, known, edge, told, wondered, lastly, since, account, again, gave, said, answered} \subseteq BOOLEAN
    /\ faults \in 0..Faults

\* The address of an edge that is on is never given back.
HeldByItsEdge == edge => address = "made"

\* Weft never says that it gave back an address the provider still holds.
SaidOnlyOfOneGone == said => address = "gone"

\* The team is told that an address may still be there, and that Weft holds its account's token no more, only once that
\* account is gone. Where nothing shows whether it is, the team is told that instead (`wondered`).
ToldOnlyOfOneLeft == told => ~account

\* In the end every address the provider made is an edge's, was given back, or is one the team was told of: nobody pays
\* for one Weft forgot.
NoneLeftBilled == [](address = "made" => <>(edge \/ address = "gone" \/ told \/ wondered))

\* An address Weft gave back is told in the end, whatever could not be written: as given back, or, once its account was
\* left and nothing says whether the provider did, as one that may still be there.
GivenBackIsTold == [](gave => <>(said \/ told))

\* Where the provider answered and only the entry could not be written, it is told as given back.
AnsweredIsSaid == [](answered => <>said)
=============================================================================
