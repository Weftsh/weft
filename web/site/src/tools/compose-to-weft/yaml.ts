// The part of YAML that compose files are written in: maps, lists, quoted and plain values, block text (`|`, `>`),
// `[a, b]` and `{a: b}`. What it does not read (an alias, `*name`) it says the line of, never guesses at. Values stay
// the text they are, since a compose file's variables are text to the app that reads them.

export type Yaml = string | null | Yaml[] | Map<string, Yaml>;

/** What a file holds, and the lines that repeat another part of it, whose values are left out. */
export interface Read {
  value: Yaml;
  aliases: number[];
}

/** A line the file cannot be read past, and why. */
export class YamlError extends Error {
  readonly line: number;
  constructor(line: number, message: string) {
    super(message);
    this.line = line;
  }
}

/** Far deeper than any compose file nests, and shallow enough that reading one never runs out of stack. */
const DEEPEST = 24;

interface Line {
  no: number;
  indent: number;
  text: string;
}

/** `line` without its comment: a `#` at its start or after a space, outside quotes. */
function uncommented(line: string): string {
  let quote = "";
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i]!;
    const starts = i === 0 || " \t[{,".includes(line[i - 1]!);
    if (quote) {
      if (quote === '"' && ch === "\\") i += 1;
      else if (quote === "'" && ch === "'" && line[i + 1] === "'") i += 1;
      else if (ch === quote) quote = "";
    } else if ((ch === '"' || ch === "'") && starts) quote = ch;
    else if (ch === "#" && starts) return line.slice(0, i);
  }
  return line;
}

/** Where the quote that opens at `from` closes, or the text's end. */
function closing(text: string, from: number): number {
  const quote = text[from];
  for (let i = from + 1; i < text.length; i += 1) {
    if (quote === '"' && text[i] === "\\") i += 1;
    else if (text[i] === quote) {
      if (quote === "'" && text[i + 1] === "'") i += 1;
      else return i;
    }
  }
  return text.length;
}

function unquoted(text: string): string {
  const quote = text[0];
  if ((quote !== '"' && quote !== "'") || closing(text, 0) !== text.length - 1) return text;
  const inside = text.slice(1, -1);
  if (quote === "'") return inside.replaceAll("''", "'");
  const escapes: Record<string, string> = { n: "\n", t: "\t", r: "\r" };
  return inside.replace(/\\(.)/g, (_, ch: string) => escapes[ch] ?? ch);
}

/** Where the `:` that ends a key stands, or -1: `8080:80` is a value, `target: 80` a key and its value. */
function keyEnd(text: string): number {
  const from = text[0] === '"' || text[0] === "'" ? closing(text, 0) + 1 : 0;
  for (let at = text.indexOf(":", from); at >= 0; at = text.indexOf(":", at + 1)) {
    if (at + 1 === text.length || text[at + 1] === " " || text[at + 1] === "\t") return from > 0 && at > from ? -1 : at;
  }
  return -1;
}

const isItem = (text: string) => text === "-" || text.startsWith("- ");
const plain = (text: string): string | null => (text === "" || text === "~" || text === "null" ? null : unquoted(text));

class Reader {
  readonly aliases: number[] = [];
  readonly #raw: string[];
  readonly #lines: Line[] = [];
  #at = 0;

  constructor(text: string) {
    this.#raw = text.split(/\r?\n/);
    this.#raw.forEach((raw, i) => {
      const text = uncommented(raw).trimEnd();
      const indent = text.length - text.trimStart().length;
      if (indent === text.length || text === "---" || text === "..." || text.startsWith("%")) return;
      if (text.slice(0, indent).includes("\t"))
        throw new YamlError(i + 1, "is indented with a tab, which YAML refuses");
      this.#lines.push({ no: i + 1, indent, text: text.slice(indent) });
    });
  }

  document(): Yaml {
    const value = this.#block(0, 0);
    const left = this.#lines[this.#at];
    if (left) throw new YamlError(left.no, "does not belong to the lines above it");
    return value;
  }

  #block(least: number, depth: number): Yaml {
    const first = this.#lines[this.#at];
    if (!first || first.indent < least) return null;
    if (depth > DEEPEST) throw new YamlError(first.no, "is nested deeper than any compose file");
    return isItem(first.text) ? this.#list(first.indent, depth) : this.#map(first.indent, depth);
  }

  #list(indent: number, depth: number): Yaml[] {
    const out: Yaml[] = [];
    for (let line = this.#lines[this.#at]; line?.indent === indent && isItem(line.text); line = this.#lines[this.#at]) {
      const rest = line.text.slice(1).trimStart();
      if (rest && !"[{|>".includes(rest[0]!) && (keyEnd(rest) >= 0 || isItem(rest))) {
        // A map (or a list) that begins on its item's own line stands at that column.
        const at = indent + line.text.length - rest.length;
        this.#lines[this.#at] = { no: line.no, indent: at, text: rest };
        out.push(this.#block(at, depth + 1));
      } else {
        this.#at += 1;
        out.push(this.#value(rest, indent, line.no, depth, false));
      }
    }
    return this.#ended(indent, out);
  }

  #map(indent: number, depth: number): Map<string, Yaml> {
    const out = new Map<string, Yaml>();
    for (
      let line = this.#lines[this.#at];
      line?.indent === indent && !isItem(line.text);
      line = this.#lines[this.#at]
    ) {
      const end = keyEnd(line.text);
      if (end < 0) throw new YamlError(line.no, "is no `key: value`");
      const key = unquoted(line.text.slice(0, end).trimEnd());
      this.#at += 1;
      const value = this.#value(line.text.slice(end + 1).trim(), indent, line.no, depth, true);
      if (key !== "<<") out.set(key, value);
    }
    return this.#ended(indent, out);
  }

  #ended<T>(indent: number, value: T): T {
    const next = this.#lines[this.#at];
    if (next && next.indent > indent) throw new YamlError(next.no, "is indented further than the lines beside it");
    return value;
  }

  /** What follows a key or a dash: on its line, or indented under it. */
  #value(text: string, indent: number, no: number, depth: number, keyed: boolean): Yaml {
    // `&name` names a part for others to repeat and `!tag` its type: neither changes what it holds.
    const rest = text.replace(/^([&!][^\s]*\s*){1,2}/, "");
    if (rest.startsWith("*")) {
      this.aliases.push(no);
      return null;
    }
    if (rest === "") {
      const next = this.#lines[this.#at];
      // A list may stand at its key's own column; under a dash, the next dash there is the next item.
      const under = next && (next.indent > indent || (keyed && next.indent === indent && isItem(next.text)));
      return under ? this.#block(next.indent, depth + 1) : null;
    }
    if (/^[|>][-+0-9]{0,2}$/.test(rest)) return this.#text(rest, indent, no);
    if (rest[0] === "[" || rest[0] === "{")
      return new Flow(this.#folded(rest, indent, no, true), no, this.aliases).value();
    return plain(this.#folded(rest, indent, no, false));
  }

  /** Block text: every line indented past the key, as it is written (`|`) or joined by spaces (`>`). */
  #text(header: string, indent: number, no: number): string {
    const lines: string[] = [];
    for (let i = no; i < this.#raw.length; i += 1) {
      const line = this.#raw[i]!;
      const blank = line.trim() === "";
      if (!blank && line.length - line.trimStart().length <= indent) break;
      lines.push(blank ? "" : line);
    }
    while (lines.at(-1) === "") lines.pop();
    const last = no + lines.length;
    while ((this.#lines[this.#at]?.no ?? Infinity) <= last) this.#at += 1;
    const margin = lines.find((line) => line !== "")?.search(/\S/) ?? 0;
    return lines.map((line) => line.slice(margin)).join(header[0] === "|" ? "\n" : " ");
  }

  /** `text` with the lines it goes on over, which are indented past its key, or for `[` and `{` until it closes. */
  #folded(text: string, indent: number, no: number, flow: boolean): string {
    const parts = [text];
    const quoted = text[0] === '"' || text[0] === "'";
    let open = flow ? depthOf(text) : 0;
    for (let next = this.#lines[this.#at]; next; next = this.#lines[this.#at]) {
      if (flow ? open <= 0 : next.indent <= indent) break;
      if (!flow && !quoted && keyEnd(next.text) >= 0) {
        throw new YamlError(next.no, "is indented further than the lines beside it");
      }
      parts.push(next.text);
      if (flow) open += depthOf(next.text);
      this.#at += 1;
    }
    if (flow && open !== 0) throw new YamlError(no, "opens a bracket that never closes");
    return parts.join(" ");
  }
}

/** How many more brackets `text` opens than it closes, outside quotes. */
function depthOf(text: string): number {
  let open = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (text[i] === '"' || text[i] === "'") i = closing(text, i);
    else if (text[i] === "[" || text[i] === "{") open += 1;
    else if (text[i] === "]" || text[i] === "}") open -= 1;
  }
  return open;
}

/** `["CMD", "curl"]` and `{ context: ., target: web }`. */
class Flow {
  readonly #text: string;
  readonly #no: number;
  readonly #aliases: number[];
  #at = 0;

  constructor(text: string, no: number, aliases: number[]) {
    this.#text = text;
    this.#no = no;
    this.#aliases = aliases;
  }

  value(): Yaml {
    const value = this.#any(0);
    if (this.#next() !== undefined) throw new YamlError(this.#no, "goes on after its bracket closes");
    return value;
  }

  /** The next character that is no space, or none at the end. */
  #next(): string | undefined {
    while (this.#text[this.#at] === " " || this.#text[this.#at] === "\t") this.#at += 1;
    return this.#text[this.#at];
  }

  #any(depth: number): Yaml {
    if (depth > DEEPEST) throw new YamlError(this.#no, "is nested deeper than any compose file");
    const first = this.#next();
    if (first === "[") {
      const out: Yaml[] = [];
      this.#each("]", () => out.push(this.#any(depth + 1)));
      return out;
    }
    if (first === "{") {
      const out = new Map<string, Yaml>();
      this.#each("}", () => {
        const key = this.#word(":,}");
        const valued = this.#next() === ":";
        if (valued) this.#at += 1;
        out.set(unquoted(key), valued ? this.#any(depth + 1) : null);
      });
      return out;
    }
    const word = this.#word(",]}");
    if (word.startsWith("*")) {
      this.#aliases.push(this.#no);
      return null;
    }
    return plain(word);
  }

  #each(close: string, read: () => void): void {
    this.#at += 1;
    while (this.#next() !== close) {
      if (this.#next() === undefined) throw new YamlError(this.#no, "opens a bracket that never closes");
      const before = this.#at;
      read();
      if (this.#next() === ",") this.#at += 1;
      else if (this.#next() !== close || this.#at === before) {
        throw new YamlError(this.#no, "opens a bracket that never closes");
      }
    }
    this.#at += 1;
  }

  /** The text up to the first of `ends`, quoted text whole. */
  #word(ends: string): string {
    const from = (this.#next(), this.#at);
    const first = this.#text[from];
    if (first === '"' || first === "'") {
      this.#at = closing(this.#text, from) + 1;
      return this.#text.slice(from, this.#at);
    }
    while (this.#at < this.#text.length && !ends.includes(this.#text[this.#at]!)) this.#at += 1;
    return this.#text.slice(from, this.#at).trimEnd();
  }
}

/** Reads `text`, or throws a [`YamlError`] naming the line it stops at. */
export function readYaml(text: string): Read {
  const reader = new Reader(text);
  return { value: reader.document(), aliases: reader.aliases };
}
