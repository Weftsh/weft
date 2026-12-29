# 0104: The guides for people at weft.sh/docs, rendered from docs/

Date: 2026-12-07. Status: accepted.

## Question

The PRD keeps the docs at /docs ("docs stay at /docs") and publishes them "as markdown plus llms.txt". weft.sh served
only what agents read (the agent skill and the reference `weft reference` generates from the contract, as Markdown),
and every "Docs" link on the site went to the repository's README on GitHub. The guides a person reads, `docs/guide.md` and
`docs/self-hosting.md`, live in the repository, where the README links them. Where do people read them on weft.sh,
and how does the site keep them true?

## Decision

- **/docs is a quick start and a list.** Hosted (the site's one call to action, with "No card until your first app
  is live" beside it) or self-hosted (the one command), each ending in a link to its own steps in the quick start's
  page, then the guides, the quick start first, then what agents read as Markdown (the skill, the reference,
  platform.json's schema). The header's and footer's "Docs" go there.
- **Each guide is rendered from docs/ as it is written there**, at `/docs/quick-start`, `/docs/guide` and
  `/docs/self-hosting`, when the site is built: the site holds no copy that could drift, and the guides stay readable
  on GitHub, where the README links them. Beside each, the list of its sections (on a phone, above it, in two
  columns).
- **Their links lead where they lead on the site.** A guide keeps the relative links that work in the repository
  (`self-hosting.md#dns`, `quick-start.md`, `../skills/weft/reference.md`); the site sends each where it leads on
  weft.sh (another guide's page, the reference's Markdown) or, for anything else in the repository, to it on GitHub (`web/site/src/docs-links.mjs`). Astro 7's Markdown processor takes no plugins without
  another package, so the links are rewritten in the HTML it renders, where an href is always written in double
  quotes. A test follows every link in each rendered guide: a page of the site that answers, a section that exists
  on it, or a file that exists in the repository.
- **Each guide is Markdown too**, at `/docs/quick-start.md`, `/docs/guide.md` and `/docs/self-hosting.md`, with the
  same links sent to the site, and all three are listed in `/llms.txt`.
- **A change to a guide checks the site again.** The three guides are inputs of the site's gate in `cargo xtask` and
  start CI though they are Markdown in `docs/`, where other docs start nothing. Each page is held to the site's bars
  like the others: axe at both widths, nothing scrolling sideways, Lighthouse on a phone.
- **Code is the site's own monospace, never coloured**: no syntax highlighter, so nothing to clash with the site's
  colours or fail contrast, and less to send. A block of code that scrolls sideways takes the keyboard's focus.

## Consequences

- A guide is edited in `docs/` alone; the site follows on its next build.
- A guide that links a file that does not exist, or a section another guide no longer has, fails the site's gate.
- The decision records the guides name (decision 0060, and so on) stay plain text, as they are in the repository.
