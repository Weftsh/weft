// What a token reaches and how long it lasts, in the CLI's words (`weft tokens`), so the page and the terminal say
// the same; and the command that makes one, held to what the API takes.

import type { Token } from "@weft/sdk";

const DAY_MS = 86_400_000;

/** How many projects a client reads are named; the rest are counted. */
const NAMED = 3;

/** The projects a client reads; those it was let read that are gone are not among them. */
function readBy(projects: readonly string[] | undefined): string {
  if (!projects) return "every project";
  if (projects.length === 0) return "no project any more";
  if (projects.length === 1) return projects[0]!;
  const more = projects.length - NAMED;
  if (more > 0) return `${projects.slice(0, NAMED).join(", ")} and ${more} more`;
  return `${projects.slice(0, -1).join(", ")} and ${projects.at(-1)}`;
}

/** `previews of shop`, `shop, production included`, `shop and blog, to read alone`, or everything for a person's own. */
export function reaches(token: Token): string {
  if (token.access === "read") return `${readBy(token.reads)}, to read alone`;
  if (!token.project) return "everything its person may do";
  return token.reach === "production" ? `${token.project}, production included` : `previews of ${token.project}`;
}

/** `for 7 more days`, `stopped`, or for as long as its person is on the team. */
export function stops(token: Token, now = Date.now()): string {
  if (token.expires_at === undefined) return "while its person is a member";
  if (token.expires_at <= now) return "stopped";
  const days = Math.ceil((token.expires_at - now) / DAY_MS);
  return days === 1 ? "for 1 more day" : `for ${days} more days`;
}

/** How many days a token works for unless said, and at most: the domain's `DEFAULT_DAYS` and `MOST_DAYS`. */
export const DEFAULT_DAYS = "30";
const MOST_DAYS = 365;

/** Why the API would refuse `name`, in its words (the domain's `check_token_name`); nothing while none is typed. */
export function wrongName(name: string): string | undefined {
  const typed = name.trim();
  if (!typed || /^[A-Za-z0-9._-]{1,40}$/.test(typed)) return undefined;
  return `“${typed}” is not a token name: 1 to 40 letters, digits, “-”, “_” or “.”`;
}

/** Why the API would refuse `days`, in its words; nothing while none is typed, which is the default. */
export function wrongDays(days: string): string | undefined {
  const typed = days.trim();
  if (!typed) return undefined;
  if (!/^[0-9]+$/.test(typed)) return `“${typed}” is not a number of days`;
  const count = Number(typed);
  return count >= 1 && count <= MOST_DAYS ? undefined : `a token works for 1 to ${MOST_DAYS} days, not ${typed}`;
}

/** What the form asks for, as typed. */
export interface NewToken {
  readonly name: string;
  readonly project: string;
  readonly days: string;
  readonly production: boolean;
}

/** The command that makes the token, saying only what is not the default; nothing until the API would take it. */
export function makeCommand({ name, project, days, production }: NewToken): string | undefined {
  const called = name.trim();
  if (!called || !project || wrongName(name) || wrongDays(days)) return undefined;
  const count = String(Number(days.trim() || DEFAULT_DAYS));
  // A name may start with a dash, which the CLI would read as a flag of its own.
  const named = called.startsWith("-") ? `--name=${called}` : `--name ${called}`;
  return [
    `weft tokens create ${named} --project ${project}`,
    ...(production ? ["--reach production"] : []),
    ...(count === DEFAULT_DAYS ? [] : [`--days ${count}`]),
  ].join(" ");
}
