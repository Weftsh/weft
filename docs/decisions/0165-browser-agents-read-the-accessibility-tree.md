# 0165: A browser agent's view of the dashboard is tested through Chrome's accessibility tree

Date: 2026-12-09. Status: accepted.

## Question

The PRD's testing strategy names, for end to end: "Playwright + agent-browser: dashboard flows, preview auth, agent
operability", and its quality gates "Accessibility (axe) + agent-browser flows" on every dashboard change. Decision
0042 made the dashboard operable by an agent in two ways: WebMCP's tools where a browser offers them (tested in
`specs/features/dashboard/agents.feature`), and its rules for browser agents (every control named, view state in the
URL). Nothing tested the second way as such an agent meets it. agent-browser (Vercel Labs) is the agent's side of
it: it reads a page's accessibility tree, shows the agent each control by its role and name with a reference, and
clicks or fills the one the agent picks. How is that tested?

## Decision

- **Chrome's accessibility tree, read as agent-browser reads it, in the Playwright features.** agent-browser is a
  native program that drives Chrome over the DevTools protocol; running it in this repository's sandbox was refused
  by its permission checker (as a downloaded program; MinIO's and workerd's servers were refused the same way), and it
  is not tried around that, here or on CI. What the agent is shown is Chrome's own accessibility tree, which
  Playwright reads over the same protocol (`Accessibility.getFullAXTree`, `tests/steps/agent-reading.ts`): every
  control that is not left out of the tree, by role and name, a link with where it leads. The features test that view.
- **Every page an agent can tell apart.** The step that runs axe at desktop and phone widths on each page (32
  scenarios) now also holds that every control has a name, that no two controls of one role share a name unless both
  are links to one place, and says which when that fails. Two buttons both named "Promote" are one choice to an agent
  reading the list, whichever row each sat in. A radio is read with the name of its group, as the tree nests it and a
  person picks it: the freeze settings' "Always on" under Previews and under Production are two choices.
- **Flows driven as an agent drives them** (`specs/features/dashboard/browser-agents.feature`). The steps read the
  tree again until the control they want is there, pick it by role and name alone (no selector, no test id), and act
  on it: setting a variable, and promoting the deployment an agent was asked for by its id, as the CLI and the API
  name it.
- **Preview auth for agents** stays as decision 0009 built it: a bypass token in a header or a query parameter, which
  `specs/features/bypass.feature` tests against the real router.

## Consequences

- The first run found four pages where an agent could not tell controls apart: every non-production deployment's
  "Promote", each server's "Copy" and "Use a password instead", and the two "Save" buttons of the settings tab. Each now
  has a name of its own that begins with what a person reads on it ("Promote main 1a2b3c4 rev_…", "Copy the command
  that adds Weft's key to srv_…", "Save production branch"), so a screen reader says the same and the visible word is
  still in the name. `Command` in `web/ui` takes what it copies (`what`) and names its button for it.
- A new control that repeats on a page (one per row) is named for its row, as "Remove KEEP_ME" was from the start.
- Read the same way by hand, every page of the dashboard on the e2e stack (the projects, servers and team pages, and
  each of the eight tabs of three projects, one with three deployments to promote) lists no control an agent cannot
  tell apart.
- Should the maintainer allow agent-browser itself on CI, its own flows can stand beside these; what they would check
  is what these steps read.
