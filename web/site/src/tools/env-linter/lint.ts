// What would go wrong with a `.env` file on Weft, and the commands that set the rest. Every command reads its value from
// the visitor's own file, or asks for it, so no value the page was given is ever written on a command line.

import { inOnePaste, looksSecret, projectName, refusedVariable } from "../common/commands.ts";
import { MOST_PASTED, tooMuch } from "../common/pasted.ts";
import { readEnv, type Variable } from "./read.ts";

export interface Finding {
  /** 0 for what is true of the whole file. */
  line: number;
  name: string;
  words: string;
  /** To be put right before the app can work with it, or be safe with it. */
  fix: boolean;
}

export interface Checked {
  findings: Finding[];
  /** Every command in one paste, or none where nothing is left to set. */
  commands: string;
  /** Variables the commands set. */
  set: number;
  /** Variables they leave out. */
  left: number;
  /** Those the commands ask for, and why they do not read them from the file. */
  asked: { name: string; why: string }[];
}

export const PROJECT_PLACEHOLDER = "my-app";
const LONGEST = 64 * 1024;

/** Keys that are known by how they start. What one is called here is what its maker calls it. The odd `KE[Y]` is so that
 * this line is not itself taken for a key by what looks for keys in this repository. */
const KNOWN: [string, RegExp][] = [
  ["an AWS access key ID", /\bAKIA[0-9A-Z]{16}\b/],
  ["a GitHub token", /\b(?:gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{22,255})/],
  ["a Slack token", /\bxox[baprs]-[A-Za-z0-9-]{10,255}/],
  ["a live Stripe key", /\b[sr]k_live_[A-Za-z0-9]{16,255}/],
  ["a private key", /-----BEGIN (?:[A-Z ]{0,20} )?PRIVATE KE[Y]-----/],
];

/** Secrets an app makes up for itself, so their length is the visitor's to choose. */
const OWN_SECRETS = /^(SESSION|COOKIE|JWT|AUTH|NEXTAUTH|BETTER_AUTH)_SECRET$|^SECRET_KEY(_BASE)?$|^APP_KEY$/;
const PLACEHOLDER =
  /^(password|secret|test|testing|example|todo|admin|root|123456)$|change[-_ ]?me|replace|^your[-_ ]|^<.*>$|^x{3,}$/i;
const IN_THE_PAGE = /^(NEXT_PUBLIC|VITE|PUBLIC|NUXT_PUBLIC|REACT_APP|GATSBY)_/;

/** What is wrong with the host a URL names where no other machine can find it by that name, or none. */
function nearby(value: string): string | undefined {
  const [, host] = /^[a-z][a-z0-9+.-]{0,20}:\/\/(?:[^\s/@]{0,512}@)?(\[::1\]|[A-Za-z0-9._-]{1,253})/i.exec(value) ?? [];
  if (!host) return undefined;
  const own = /^(localhost|127\.\d+\.\d+\.\d+|0\.0\.0\.0|\[::1\]|host\.docker\.internal)$/i;
  if (own.test(host))
    return `\`${host}\` is whatever machine the app runs on. Give the address it has for your servers.`;
  return host.includes(".")
    ? undefined
    : `\`${host}\` is a name only your own network knows. Give one your servers can reach.`;
}

/** What is to be said of one variable that is set, the first thing being the one that matters most. */
function* said({ name, value, quote, open, hash, trailing }: Variable): Generator<[words: string, fix: boolean]> {
  if (open) yield ["Its quote does not close on a line of its own, so programs read it differently.", true];
  if (hash) yield ["It has a `#` outside quotes, where some programs stop reading. Put the value in quotes.", true];
  if (!quote && /\s/.test(value)) {
    yield ["It has spaces outside quotes, which a shell that loads the file stops at. Put it in quotes.", false];
  }
  if (trailing) yield ["Spaces follow it on its line. Take them out, or put the value in quotes.", false];
  if (quote === '"' && /\\[nr"]/.test(value)) {
    yield ["It has a `\\` inside double quotes, where `\\n` stands for a line break.", false];
  }
  if (PLACEHOLDER.test(value) && looksSecret(name, value)) {
    yield ["Its value is a placeholder. Put the real one in.", true];
  } else if (OWN_SECRETS.test(name) && value.length < 32) {
    const has = `It is ${value.length} ${value.length === 1 ? "character" : "characters"} long`;
    yield [`${has}. It takes 32 random ones to be safe from guessing: \`openssl rand -hex 32\` prints 64.`, true];
  }
  const prefix = IN_THE_PAGE.exec(name)?.[0];
  if (prefix && /SECRET|PASSW|PRIVATE/.test(name)) {
    yield [`Names that start with \`${prefix}\` are written into pages, so every visitor would get it.`, true];
  }
  const near = nearby(value);
  if (near) yield [near, true];
  if (name === "NODE_ENV" && value !== "production") {
    yield ["The build and the app both get it. For production it should say `production`.", false];
  }
  if (/^[sr]k_test_/.test(value)) yield ["It is a Stripe test key, which charges no real card.", false];
}

/** Why a command cannot read `variable` from the file, or none where it can. */
function unreadable(variable: Variable, twice: boolean, names: ReadonlySet<string>): string | undefined {
  const { name, before, value, quote } = variable;
  if (twice) return "it is in the file more than once";
  if (variable.open || variable.hash || variable.trailing || quote === "`") return "programs read its line differently";
  if (value.includes("\n")) return "it runs over more than one line";
  if (quote && (value.includes("\\") || value.includes(quote))) return "its `\\` may stand for something else";
  const [, other] = quote === "'" ? [] : (/\$\{?([A-Za-z_][A-Za-z0-9_]{0,255})/.exec(value) ?? []);
  if (other && names.has(other)) return `it is made from \`${other}\`, and Weft fills nothing in`;
  return before === `${name}=` || before === `export ${name}=` ? undefined : "spaces stand round its name or its `=`";
}

/** What prints `variable`'s value from the file: its line without the name, and without the quotes round it. */
function reads({ before, quote }: Variable): string {
  if (!quote) return `sed -n 's/^${before}//p' .env`;
  const pattern = `s/^${before}${quote}\\([^${quote}]*\\)${quote}.*/\\1/p`;
  return quote === '"' ? `sed -n '${pattern}' .env` : `sed -n "${pattern}" .env`;
}

/** Where git has the file, a key in it is no secret any more. */
function known(variables: readonly Variable[]): Finding[] {
  const found = KNOWN.filter(([, shape]) => variables.some(({ value }) => shape.test(value))).map(([what]) => what);
  if (found.length === 0) return [];
  const what = found.length === 1 ? found[0] : `${found.slice(0, -1).join(", ")} and ${found.at(-1)}`;
  const words =
    `It holds what looks like ${what}. \`git log --all --oneline -- .env\` prints each commit that touched this ` +
    "file: if it prints any, make new ones.";
  return [{ line: 0, name: "", words, fix: false }];
}

export function checkEnv(text: string, project = ""): Checked | { refused: string } {
  const refused = tooMuch(text, ".env files");
  if (refused) return { refused };
  const { variables, unread } = readEnv(text.slice(0, MOST_PASTED));
  const last = new Map(variables.map((variable) => [variable.name, variable]));
  const first = new Map<string, number>();
  const findings = known(variables);
  for (const line of unread)
    findings.push({ line, name: "", words: "It names nothing to set before an `=`.", fix: true });

  const left = new Set<string>();
  const from: string[] = [];
  const asked: Checked["asked"] = [];
  const into = projectName(project) ?? PROJECT_PLACEHOLDER;
  const names = new Set(last.keys());
  for (const variable of variables) {
    const { line, name, value } = variable;
    const say = (words: string, fix: boolean) => findings.push({ line, name: name.slice(0, 80), words, fix });
    const before = first.get(name);
    if (before === undefined) first.set(name, line);
    else say(`It is on line ${before} as well. The last one counts.`, true);
    if (last.get(name) !== variable) continue;
    const no = refusedVariable(name);
    if (no || !value || value.length > LONGEST) {
      left.add(name);
      if (no) say(`Left out: ${no}.`, name !== "PORT");
      else if (value) say("Left out: a value is at most 64 KB.", true);
      else if (variable.hash) say("Left out: from its `#` on it reads as a comment. Put the value in quotes.", true);
      else say("Left out: it is empty, and a variable on Weft has a value.", false);
      continue;
    }
    for (const [words, fix] of said(variable)) say(words, fix);
    const why = unreadable(variable, before !== undefined, names);
    if (why) asked.push({ name, why });
    else from.push(`${reads(variable)} | weft env set ${into} ${name}`);
  }
  // Each `env set` deploys again what runs, so all but the last are told to wait for it.
  const all = [...from, ...asked.map(({ name }) => `weft env set ${into} ${name}`)];
  const commands = inOnePaste(all.map((command, i) => (i < all.length - 1 ? `${command} --no-redeploy` : command)));
  findings.sort((a, b) => a.line - b.line);
  return { findings, commands, set: all.length, left: left.size, asked };
}

export const ENV_EXAMPLE = `# An example: paste your own over it
NODE_ENV=production
PORT=3000
DATABASE_URL=postgres://shop:hunter2@localhost:5432/shop
SESSION_SECRET=keyboard-cat
STRIPE_SECRET_KEY=sk_test_replace_me
MAIL_FROM="Shop <orders@shop.example>"
CURRENCY=usd
CURRENCY=eur
`;
