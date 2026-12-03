// The API and the CLI write commands and names between backticks (`weft members add monalisa`, `9LIVES` is not a
// variable name): on a page those are code, not punctuation. Pure, so it is tested without a browser.

export interface Span {
  readonly text: string;
  readonly code: boolean;
}

/** `text` cut into plain and code spans at its backticks. An unmatched backtick stays as it was, in plain text. */
export function spans(text: string): readonly Span[] {
  const parts = text.split("`");
  // An even number of parts means the last backtick opened a span nobody closed.
  const unclosed = parts.length % 2 === 0 ? parts.pop() : undefined;
  const out: Span[] = parts.map((part, index) => ({ text: part, code: index % 2 === 1 }));
  if (unclosed !== undefined) out.push({ text: `\`${unclosed}`, code: false });
  return out.filter((span) => span.text !== "" || span.code);
}
