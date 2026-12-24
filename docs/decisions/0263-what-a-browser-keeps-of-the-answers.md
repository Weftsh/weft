# 0263: What a browser keeps of the dashboard's answers, for whom, and when it goes

Date: 2026-12-24. Status: accepted. Issue #707, of epic #398. On 0259 and 0042.

## Question

The dashboard is to draw a page seen before at once, also after a reload. For that, answers about a team stay on a
person's computer. Which ones, what of them never, how much, for whom, and until when?

## Decision

- **A list says what is kept** (`web/dashboard/src/kept-list.ts`): the thirteen reads that fill the pages opened most. An
  operation that is not on it is never kept, so a new one is not until somebody has looked at what it answers.
- **Not kept**: any answer that hands out a secret (`secrets::HANDS_OUT`; a test holds the list to it), nor logs, build
  output, the activity log, members and tokens. Left out of what is kept:
  - a server's `add_key` and `install_command`, and the bucket's `access_key_id`: no secrets, but parts of how to get in;
  - of a deployment, also inside a project: `error`, `failed` of `moving_over` and `also_moving_over`, and `note` of
    `smoke`. They hold what a build, an app or Chrome printed, which may be a secret that is no variable. That
    it failed is kept. The types refuse a new field the test does not name.

  No page needs one at first.
- **One entry of `localStorage`, `weft_kept`**, holds it all: the mark (0259), the newest word on the team (which one, or
  that there is none) with the time it was asked, the shape, and the answers, each with the time it was asked. So each
  change is one write, and the team's answers go in the same step as the word that ends them.
- **For whom**: only what is under the browser's mark is drawn, and only of the team the tab was told, if it was told one.
  The rules are the model's (`specs/tla/KeptAnswers.tla`; `specs/README.md`, "What the dashboard has to keep").
- **When it goes**: at the next page opened under another mark, or under none; at a newer word that names another team or
  none; at the next write under another shape. There is no limit in days: a mark lasts 12 hours, as the session does, and
  nothing is drawn without it.
- **A form that saves waits for the page's own answer** (`src/current.tsx`): filled from a kept one, it would write back
  what somebody changed since. A choice saved as it is made follows the answers.
- **Two teams named in the same millisecond**: neither is the newer word, so nothing of either is kept until a later
  answer. The model gives each question a moment of its own; a page that opens asks several in one.
- **The bound is 1,000,000 characters**, the entry's name included, about a fifth of what a browser gives a site. The
  oldest answers go first. One that is larger by itself is not kept.
- **One Web Lock is held** around reading and writing back. Without it, an older answer lands on a newer one, or brings an
  old team back. **A browser without locks keeps nothing.**
- **The shape, a text the caller hands in, says which answers fit the code.** The word on the team holds under any shape,
  or a tab of an older deploy could bring an old team's answers back.
- **A time ahead of the clock counts as nothing kept**, so a clock put back holds no newer answer off.
- **Storage that is missing, full, refused or unreadable is as if nothing was kept.** Where it is full, the old
  answers go, and the word on the team stays if it fits.

Leaving out one more field empties no browser: what was kept goes in 12 hours.

## Other ways

- **An entry for each answer.** A tab closed between two writes leaves half a change: the new team's word with the old
  team's answers, or the other way round.
- **The dashboard's version for the shape.** Each of a day's many deploys would empty every browser.
- **IndexedDB.** It is read later than the first draw.
- **Encrypting it.** The key would lie beside it.

## Evidence

- `web/dashboard/src/kept-answers.test.ts`, the rules; `kept-list.test.ts`, the list; `kept.test.ts`
  (#709). `scripts/shape.mjs`, the shape.
