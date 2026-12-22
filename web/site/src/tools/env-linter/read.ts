// A `.env` file as the programs that load one read it (dotenv, Docker Compose): a name, `=`, and a value that may stand
// in quotes and run over lines. One pass, forwards, so a hostile paste costs what its length does.

export interface Variable {
  /** The line it starts on, from 1. */
  line: number;
  name: string;
  value: string;
  /** The quote it stands in, or none. */
  quote: string;
  /** What stands before the value, as the file has it: `NAME=`, `export NAME=`, `NAME = `. */
  before: string;
  /** Its quote never closes, or something follows the quote that does. */
  open: boolean;
  /** Text follows a `#` outside quotes. */
  hash: boolean;
  /** Spaces stand after it on its line. */
  trailing: boolean;
}

export interface Read {
  variables: Variable[];
  /** Lines that say something and set nothing. */
  unread: number[];
}

/** Where `quote` closes at or after `from`, or -1. A backslash keeps the one after it from closing. */
function closing(text: string, quote: string, from: number): number {
  let at = text.indexOf(quote, from);
  while (at > from && text[at - 1] === "\\") at = text.indexOf(quote, at + 1);
  return at;
}

export function readEnv(source: string): Read {
  const text = source.replaceAll("\r\n", "\n").replace(/^\uFEFF/, "");
  const variables: Variable[] = [];
  const unread: number[] = [];
  /** Quotes that close nowhere further down: looked for once, not again on each line. */
  const never = new Set<string>();
  let line = 0;
  let from = 0;
  while (from <= text.length) {
    line += 1;
    const found = text.indexOf("\n", from);
    const end = found < 0 ? text.length : found;
    const said = text.slice(from, end);
    const start = from;
    from = end + 1;
    const plain = said.trim();
    if (!plain || plain.startsWith("#")) continue;
    const equals = said.indexOf("=");
    const name = said
      .slice(0, Math.max(equals, 0))
      .trim()
      .replace(/^export\s+/, "");
    if (!name) {
      unread.push(line);
      continue;
    }
    const rest = said.slice(equals + 1);
    const lead = rest.length - rest.trimStart().length;
    const at = start + equals + 1 + lead;
    const held = { line, name, before: text.slice(start, at), open: false, hash: false, trailing: false };
    const first = text[at] ?? "";
    const quote = at < end && /["'`]/.test(first) ? first : "";
    if (!quote) {
      const hash = rest.indexOf("#");
      const value = (hash < 0 ? rest : rest.slice(0, hash)).trim();
      variables.push({ ...held, value, quote, hash: hash >= 0, trailing: hash < 0 && rest !== rest.trimEnd() });
      continue;
    }
    const close = never.has(quote) ? -1 : closing(text, quote, at + 1);
    if (close < 0) never.add(quote);
    const after = close < 0 ? -1 : text.indexOf("\n", close);
    const last = after < 0 ? text.length : after;
    const tail = close < 0 ? "" : text.slice(close + 1, last).trim();
    if (close < 0 || (tail && !tail.startsWith("#"))) {
      variables.push({ ...held, value: rest.trim(), quote, open: true });
      continue;
    }
    const value = text.slice(at + 1, close);
    variables.push({ ...held, value, quote });
    line += value.split("\n").length - 1;
    from = last + 1;
  }
  return { variables, unread };
}
