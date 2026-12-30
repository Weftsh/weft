# `KeptAnswers.tla`

## What it models

What a browser keeps of the dashboard's answers between visits (epic #398): two tabs reading the mark of the browser's
sign-in, asking the control plane, drawing what is kept, keeping what comes and closing half-way; people signing out in
a tab and in again, the same or another; the session ending elsewhere; its member moved to another team or left on none;
a page with several answers, any of which may say so

## What was checked

**Yes**, every CI run that touches a spec: every state of `KeptAnswersMC` (211,589 of them, the two tabs taken as alike:
two people, two teams, two sign-ins, two questions, one move), and of `KeptAnswersGoneMC` with liveness (31,991, nobody
moved). Ten designs must break: kept by login, written without looking at the mark again, cleared only by the tab that
signs out, read and written in two steps, answers that do not name their team, an answer that puts a missing mark right,
a page of the old team left showing, a member on no team taken for an error, an old team's answers removed without
keeping the word that did it, and an answer not shown because the browser has no mark

## What `KeptAnswers` claims

- `OnlyThisSignIns`: no tab draws an answer that was kept under another sign-in than the one the browser has now.
- `OnlyTheTeamTold`: once the control plane has told a tab which team its session acts for, or that it is on none, the
  tab shows no answer of another team, kept or fresh. That holds for what already showed when it was told.
- `OnlyTheTeamSaid`: once a tab has dealt with an answer that names the team, or says there is none, nothing that was
  asked for before it is kept of another team under the browser's mark, however late it comes and in whichever tab.
- `NeverOlder`: an answer never takes the place of a kept one whose question was asked after its own.
- `NothingHeldBack`: an answer is shown when it comes under the mark its question was asked under, or under none if there
  was none, and no newer one has named the team. The claims above say only what is never shown, so a dashboard that
  shows nothing would keep them all.
- `GoneInTheEnd`: once a sign-in was signed out of, replaced by another, or said by the control plane to be over, what
  was kept from it goes and stays gone, the word on its team too, as soon as a page of the dashboard is opened after
  the last write. That holds too for what another tab wrote just after the sign-out.

Each rule below names the action of `KeptAnswers.tla` it puts in words. Where the two differ, the model is right.

What the control plane has to keep (decision 0259; held by `bins/control-plane/src/http/mark_tests.rs`, and rule 4 by
`team_named_tests.rs` beside it):

1. Each sign-in gives the browser a new mark, together with the session's cookie, also when the same person signs in
   again. No mark is ever used twice (`SignIn`).
2. Signing out clears the mark, and so does the answer that the session is over (`SignOut`, `Refused`). That answer may
   come late and clear the mark of somebody who signed in since: they lose what is kept, and are drawn nothing that was
   kept of anybody else's.
   The demo (decision 2439) is one more sign-in here: its link sets a new mark, and leaving it clears that.
3. Nothing but a sign-in sets a mark. `KeptAnswersMC.must-fail-mended.cfg` has an answer set one that is missing: it
   comes after its person signed out, their mark is back, and the browser draws their answers. A browser without a
   mark keeps nothing, and draws nothing that was kept, until its next sign-in, which is 12 hours away at most. The
   answers that come it still shows.
4. Every answer the dashboard shows or keeps names the team it was made for (`Answer`), in the header `x-weft-team`.
   `KeptAnswersMC.must-fail-guessed.cfg` takes them to be of the team heard last: an answer on its way while its member
   was moved passes for the other team's. Not keeping such an answer is not enough, as it is shown all the same.

What the dashboard has to keep. Held in `web/dashboard/src`: what a tab shows (rules 2, 4, 5, 7 to 9) by `whose.test.ts`
and `use-operation-teams.test.ts`, what is kept (1, 3, 4, 6, 10) by `kept-answers.test.ts`, and that the two are joined, from
the page's first draw on, by `kept.test.ts`. The scenarios of `features/dashboard/moving-around.feature` under "What I have
seen is there at once after a reload and in a new tab" hold it in a browser, against the real control plane:

1. Keep an answer under the mark the tab read before it asked, with the team it names and the time it was asked, never
   under a login (`Ask`, `Write`). `KeptAnswersMC.must-fail-login.cfg` draws what was kept before the same person signed
   in again.
2. When the answer comes, look at the mark again (`Arrive`). If it is not the one read before the question, drop the
   answer: neither shown nor kept. `KeptAnswersMC.must-fail-unlooked.cfg` keeps one person's late answer as the next
   one's. With no mark then and none now, the answer is shown, and not kept, nor is its word on the team (rule 10):
   `KeptAnswersMC.must-fail-markless.cfg` drops it, and a browser that signed in before there were marks shows nothing.
   That the session is over is acted on whatever the mark says (`Refused`): that answer has cleared the mark itself,
   before a script can look.
3. Reading what is kept and writing it back is one step across tabs, and the write gives way to a kept answer to the
   same question that was asked for later (`Write`). `localStorage` alone does not give that step, as the HTML standard
   promises no lock between tabs: hold one around both, a Web Lock for example. In
   `KeptAnswersMC.must-fail-unlocked.cfg` the older of two answers lands on the newer one.
4. Before drawing what is kept, look at the mark in the same go (`Draw`). Draw only what was kept under it, and without a
   mark nothing. A tab that was told its team draws only what is of that team, and one told "none" (rule 9) nothing.
5. A tab that finds another mark than it began with, or none where it had one, begins afresh with what it found: it
   forgets its team and clears what it shows (`ReadMark`).
6. Whoever reads the mark removes what is kept under another, and everything when there is no mark. Every page reads it
   first of all (`Load`, `ReadMark`). The tab that signs out is not enough: in `KeptAnswersGoneMC.must-fail-signer.cfg`
   another tab writes just after it, and that stays for good.
7. The newest question's answer says which team it is, for the whole page. An answer to an older question that names
   another team is dropped: neither shown nor kept, and it takes nothing down (`Arrive`).
8. When the newest question's answer names a team, everything the page shows of any other is taken down at once,
   whichever answer it is: `auth.whoami` is enough (`Arrive`). That holds too for the first answer a page gets, for what
   it had drawn from what was kept. In `KeptAnswersMC.must-fail-left.cfg` each part of the page waits for its own next
   answer, and the old team's projects stand there after the tab was told the new team.
9. A 403 from `auth.whoami` says that the session is on no team (removed from the only one, asked onto one, too new). It
   is an answer that names the team "none", so rules 2, 4, 7, 8 and 10 hold for it (`Answer`). The sign-in and its mark
   are still the same, so nothing else catches this: `KeptAnswersMC.must-fail-stays.cfg` takes it for an error, and what
   was kept of the team stays. A 403 from another operation may only mean that this person may not do that: it says
   nothing here.
10. Keep the newest word on the team beside the answers: the mark it was asked under, the team or "none", and the time
    it was asked (`Write`). A newer word that names another team removes every kept answer of the old one, in the same
    step under the lock of rule 3. An answer older than that word is kept only if it is of the team the word names. In
    `KeptAnswersMC.must-fail-forgotten.cfg` the answers go but the word is not kept, and a late answer brings the old
    team back. The word goes with the mark, as the answers do (rule 6).

Taken as given: a tab reads the mark at once; the tabs share one clock, so the times they asked at can be compared;
looking at the mark and at what is kept, one right after the other, is one step for drawing. So is reading the mark and
removing what is kept under another: do both under the lock of rule 3. Not taken as given: that nothing happens between
looking at the mark and writing. No lock holds the mark still, and the claims hold all the same.

Not modelled: what already stands on a page nobody touches after somebody signs out in another tab. Without a mark such
a page cannot tell that anybody did, so an answer that was on its way to it is shown there too. Not promised: a page
that has not been told its team yet may draw the team its member was on before, or was removed from, until one tab of
the browser has dealt with an answer that says so. A tab closed between hearing that and writing it down leaves it to
the next page, which asks `auth.whoami` again. One answer is followed on the screen and where it is kept; any other
answer of the page or the browser is there for what it says of the team, which is one for all of them.
