// The API and the CLI write commands and names between backticks (`weft members add monalisa`, `9LIVES` is not a
// variable name): on a page those are code, not punctuation. A time they tell a person (2026-12-24 22:42 UTC) is one
// thing to read, so it is a span of its own. Pure, so it is tested without a browser.

export interface Span {
  readonly text: string;
  readonly code: boolean;
  /** A time, which stays on one line. */
  readonly time?: true;
}

/** A time as `Timestamp::to_the_minute` (crates/domain) writes it. */
const TIME = /(\d{4}-\d{2}-\d{2} \d{2}:\d{2} UTC)/;

/** Plain `text` cut at its times: `split` puts what the group matched at every odd place. */
function timed(text: string): readonly Span[] {
  return text
    .split(TIME)
    .map((part, index): Span =>
      index % 2 === 1 ? { text: part, code: false, time: true } : { text: part, code: false },
    );
}

/** `text` cut into plain spans, times, and code at its backticks. An unmatched backtick stays as it was, in plain
 * text. */
export function spans(text: string): readonly Span[] {
  const parts = text.split("`");
  // An even number of parts means the last backtick opened a span nobody closed.
  const unclosed = parts.length % 2 === 0 ? parts.pop() : undefined;
  const out: Span[] = parts.flatMap((part, index) => (index % 2 === 1 ? [{ text: part, code: true }] : timed(part)));
  if (unclosed !== undefined) out.push(...timed(`\`${unclosed}`));
  return out.filter((span) => span.text !== "" || span.code);
}
