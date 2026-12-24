// When a line about an old answer says it was last read: "This list is old: last read at 23:54." The page gives the
// day too once the answer is from before today (src/stamp.ts), which it becomes while a scenario runs over midnight.

const DAY = String.raw`\w{3} \d+ \w+ `;
const TIME = String.raw`\d\d:\d\d`;

/** The line that says `what` is old, and in it when that was last read. */
export function oldLine(what: string): RegExp {
  return new RegExp(`${what} old: last read at ((?:${DAY})?${TIME})\\.`);
}

/** When `line` says that `what` was last read. */
export function lastRead(line: string, what: string): string {
  const [, at] = oldLine(what).exec(line) ?? [];
  if (at === undefined) throw new Error(`"${line}" does not say when ${what} last read`);
  return at;
}

/** `at` as the page writes it from then on: the same, or, for a time alone, with its day once midnight has passed. */
export function stillAt(at: string): RegExp {
  return new RegExp(`^${new RegExp(`^${TIME}$`).test(at) ? `(?:${DAY})?` : ""}${at}$`);
}
