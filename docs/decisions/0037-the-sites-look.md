# 0037: weft.sh's look

Date: 2026-12-02. Status: accepted.

## Question

The maintainer asked for "UX magic" on the marketing site, leaning on Anthropic's marketing and design for
interpretation, so that it does not read as a plain site anyone would call AI slop. The PRD says the designs
live on the mockups canvas, and the first site followed it: Space Grotesk and Inter, a black terminal, three
rounded cards in a row, mint-green accents. That is the look most generated landing pages share. What does
weft.sh look like instead, within the gates it is held to?

## Decision

- **Paper, ink and one thread of clay.** Warm off-white grounds, near-black ink, and a clay accent used for
  threads and marks. Text in clay uses a darker clay that keeps AA contrast on every background. An olive
  appears only as a thread in the loom.
- **Editorial type.** Newsreader, a serif made for reading on screens, for headlines, questions and asides;
  Schibsted Grotesk, drawn for a newspaper, for everything else. Both self-hosted and preloaded, as before.
- **One picture, and it says what the name means.** In weaving, the weft is the thread carried across the
  warp. The hero draws a loom: the servers are the warp, each app a thread woven across them, with a knot
  where it runs (one server per app today, as placement does). It is SVG computed from the copy
  (`src/loom.ts`), drawn in once on load. The share picture draws the same loom.
- **The rest is made of the product.** The push as the server reports it; a vercel.json with what Weft does
  with each part written in the margin; the bill as a receipt, its $0.00 of markup circled by hand. Small
  line drawings on clay shapes beside the reasons to move. Rules and columns instead of cards.
- **Motion with a reason, and never at the cost of the gates.** Threads draw in once, sections rise a little
  as they scroll into view where the browser can tie that to scrolling, and the questions open smoothly. Only
  movement, never fading text, so contrast is always what axe measures, and none at all for a visitor who
  asks for less motion. No script is added for any of it.
- **Nothing in the copy changes its promises.** One call to action with the same words, no card needed beside
  each, the price on the home page, the five objections, social proof slots still empty. The words added are
  descriptions of what the product does, held to what it does (the cron note is decision 0035's).

## Why

- The maintainer named Anthropic's design as the reference: its warmth, serif headlines, restraint and hand
  drawn illustration. This takes those principles, not its brand, fonts or drawings.
- A picture of the name's meaning is something only Weft can have; a dark terminal and three cards are
  something every site has.
- The gates held: Lighthouse performance and accessibility 100 on every page as a phone, LCP under 0.9 s,
  axe clean at desktop and phone widths, nothing fetched from elsewhere.

## What this leaves for later

- The dashboard, when it exists, takes the same tokens and type.
- The mockups canvas still shows the first look; it should be redrawn from the site, or marked as replaced.
