// Whose answers a tab may show: the rules of "What the dashboard has to keep" in specs/tla/KeptAnswers.md, as far as they
// are about what a tab holds in memory (the model is KeptAnswers.tla beside it). Plain functions: `use-operation.ts`
// asks them about every call, and takes everything down when `began` goes up.

import type { Answer, SessionOperationId } from "@weft/sdk";

/** What a tab knows of the session it acts with. */
export interface Tab {
  /** The mark it read last, if the browser had one. */
  readonly mark: string | undefined;
  /** How many times it began afresh: what was there before is of another team or another sign-in. */
  readonly began: number;
  /** The newest question whose answer named the team, and that team: `null` is none. */
  readonly told?: { readonly team: string | null; readonly at: number };
}

/** A question on its way: its place in the order of asking, and how the tab was when it was asked. */
export interface Question {
  readonly id: SessionOperationId;
  readonly at: number;
  readonly under: string | undefined;
  readonly began: number;
}

/** The tab once it has looked at the mark: afresh if that is another than it had (rule 5). */
export function looked(tab: Tab, mark: string | undefined): Tab {
  return mark === tab.mark ? tab : { mark, began: tab.began + 1 };
}

/** The team an answer names, `null` for none, or nothing when it says nothing of it. */
export function teamOf(id: SessionOperationId, { status, team, body }: Answer): string | null | undefined {
  if (id !== "auth.whoami") return team;
  // Rule 9: of `auth.whoami` alone, a 403 says that the session is on no team.
  if (status === 403) return null;
  // Its body named the team before any answer had the header.
  return team ?? (body as { team?: string } | null)?.team;
}

/** The tab once it drew what was kept of `team` before anything answered. The first answer that names another takes
 * that down (rule 8), so it counts as told by a question older than any. */
export function drew(tab: Tab, team: string): Tab {
  return tab.told ? tab : { ...tab, told: { team, at: 0 } };
}

/** What an answer makes of the tab, and whether it may be shown. `mark` is the browser's as the answer comes. */
export function arrived(
  tab: Tab,
  question: Question,
  answer: Answer,
  mark: string | undefined,
): { readonly tab: Tab; readonly takes: boolean } {
  // The session is over, whatever the mark says: this answer cleared it. A tab told nothing yet shows nothing.
  if (question.id === "auth.whoami" && answer.status === 401) {
    const afresh = tab.told !== undefined || mark !== tab.mark;
    return { tab: { mark, began: tab.began + (afresh ? 1 : 0) }, takes: true };
  }
  const now = looked(tab, mark);
  // Rule 2: the browser is signed in anew since, or no more.
  if (question.under !== mark) return { tab: now, takes: false };
  const team = teamOf(question.id, answer);
  // From a control plane that does not name the team yet: it may be the old team's if it was asked for before the tab
  // was told another.
  if (team === undefined) return { tab: now, takes: question.began === now.began };
  const { told } = now;
  // Rule 7: an older question's answer takes nothing down.
  if (told && question.at < told.at) return { tab: now, takes: team === told.team };
  // Rule 8: the newest question's answer says which team it is, for the whole page.
  const began = now.began + (told && told.team !== team ? 1 : 0);
  return { tab: { mark, began, told: { team, at: question.at } }, takes: true };
}
