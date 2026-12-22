// What an address asks of the page it opens: the one place the dashboard reads one, as `links.ts` is the one place
// it writes one (an ESLint rule holds the first, decision 0042). Whoever gets a member to open a link writes these
// values, so each comes out as something the dashboard knows, a tab, a period, a name a project may have, or not at
// all; never as text for a page to draw.

import { isTab, isTeamTab, type Tab, type TeamTab } from "./links.ts";
import { type Period, periodOf } from "./metrics-periods.ts";
import { isProjectName } from "./project-name.ts";

export interface Asked {
  /** The project it names, whether or not the team has one; nothing where no project could be called that. */
  readonly name: string | undefined;
  /** The project's tab: the first, deployments, unless it names another. */
  readonly tab: Tab;
  /** The team's tab: the first, members, unless it names another. */
  readonly teamTab: TeamTab;
  /** How far back the metrics look: the last hour, unless it names another period offered. */
  readonly period: Period;
  /** Back from paying at Stripe, which adds `paid`: a reason to ask how the plan stands, never proof of it. */
  readonly paid: boolean;
}

export function askedOf(query: Pick<URLSearchParams, "get" | "has">): Asked {
  const [name, tab] = [query.get("name"), query.get("tab")];
  return {
    name: name !== null && isProjectName(name) ? name : undefined,
    tab: isTab(tab) ? tab : "deployments",
    teamTab: isTeamTab(tab) ? tab : "members",
    period: periodOf(query.get("hours")),
    paid: query.has("paid"),
  };
}

/** What a link to `url` asks. */
export function askedAt(url: URL): Asked {
  return askedOf(url.searchParams);
}

/** This page's own address, for sign-in to come back to: handed on as it is, never drawn. */
export function pathHere(): string {
  return typeof window === "undefined" ? "/" : window.location.pathname + window.location.search;
}
