// Where each page is. View state lives in the query string (decision 0042), so every link here can be
// bookmarked, shared and reloaded.

export const TABS = [
  { id: "deployments", label: "Deployments" },
  { id: "variables", label: "Variables" },
  { id: "domains", label: "Domains" },
  { id: "logs", label: "Logs" },
  { id: "metrics", label: "Metrics" },
  { id: "jobs", label: "Jobs" },
  { id: "access", label: "Access" },
  { id: "settings", label: "Settings" },
] as const;

export type Tab = (typeof TABS)[number]["id"];

export function isTab(value: string | null): value is Tab {
  return TABS.some((tab) => tab.id === value);
}

/** A project's page, on one of its tabs (the first, deployments, when left out). */
export function projectHref(name: string, tab?: Tab): string {
  const query = new URLSearchParams({ name });
  if (tab) query.set("tab", tab);
  return `/project/?${query.toString()}`;
}

/** A project's metrics, looking back over `hours` (the last hour, when left out). */
export function metricsHref(name: string, hours?: number): string {
  const href = projectHref(name, "metrics");
  return hours === undefined || hours === 1 ? href : `${href}&hours=${hours}`;
}

/** The team's servers. */
export const SERVERS_HREF = "/servers/";

/** The team's private networks (decision 0167), led to from the list of projects and each project's Access tab. */
export const NETWORKS_HREF = "/networks/";

/** The marketplace (decision 0214): curated services, Self-Hosted Neon, BYO-S3 backup. */
export const MARKETPLACE_HREF = "/marketplace/";

export const TEAM_TABS = [
  { id: "members", label: "Members" },
  { id: "tokens", label: "Tokens" },
  // Only where the control plane mails alerts (`WhoAmI.mails`, decision 0100).
  { id: "alerts", label: "Alerts" },
  // Always shown: outbound Standard Webhooks (decision 0209).
  { id: "webhooks", label: "Webhooks" },
  { id: "activity", label: "Activity" },
  { id: "storage", label: "Storage" },
  // Only where the control plane bills (`WhoAmI.bills`, decision 0087).
  { id: "plan", label: "Plan" },
  // Same gate: referral rewards are Stripe credits (decision 0198).
  { id: "referrals", label: "Referrals" },
] as const;

export type TeamTab = (typeof TEAM_TABS)[number]["id"];

export function isTeamTab(value: string | null): value is TeamTab {
  return TEAM_TABS.some((tab) => tab.id === value);
}

/** The team's page, on one of its tabs (the first, members, when left out). */
export function teamHref(tab?: TeamTab): string {
  return tab ? `/team/?tab=${tab}` : "/team/";
}

/** Whether `path` is one of the dashboard's own pages, which it opens without loading the page again. */
export function isDashboardPage(path: string): boolean {
  return (
    path === "/" ||
    path === "/project/" ||
    path === SERVERS_HREF ||
    path === NETWORKS_HREF ||
    path === MARKETPLACE_HREF ||
    path === teamHref()
  );
}
