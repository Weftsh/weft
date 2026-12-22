// How much of a paste a tool reads. It is read again with each key typed, on the visitor's own machine, so a file far
// larger than any of its kind is turned away before it is looked at, rather than hanging the tab.

/** Characters: some thirty times the longest real `.env` or compose file. A box takes one more and no further
 *  (`maxlength`), so a browser never lays out megabytes, and a paste that was cut is still told from one that fits. */
export const MOST_PASTED = 256 * 1024;
export const MOST_TYPED = MOST_PASTED + 1;
export const MOST_LINES = 5_000;

/** Why `text` is not read, in words, or none where it is. */
export function tooMuch(text: string, kind: string): string | undefined {
  if (text.length > MOST_PASTED) {
    return `That is more than this page reads: ${kind} of up to 256 KB.`;
  }
  let lines = 1;
  for (let at = text.indexOf("\n"); at >= 0; at = text.indexOf("\n", at + 1)) lines += 1;
  if (lines > MOST_LINES) {
    return `That has ${lines.toLocaleString("en-US")} lines, more than this page reads: ${kind} of up to 5,000.`;
  }
  return undefined;
}
