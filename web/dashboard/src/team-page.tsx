"use client";

// The team's page: its members, the tokens that reach its projects, the endpoints that receive its events
// (decision 0209), where its alerts are mailed (only where the control plane mails them, decision 0100), who changed
// what, the bucket its servers keep builds in, and, where the control plane bills, the plan that pays
// for it (decision 0087). A team is one customer, a person or an organisation, and its
// servers and projects are its own (decision 0041). Which tab is open is in the query string; each tab's code loads
// when it is opened, so the page keeps to its JavaScript budget.

import { TabLinks } from "@weft/ui";

import { TEAM_TABS, teamHref, type TeamTab } from "./links.ts";
import { Shell } from "./session.tsx";
import { later } from "./later.tsx";
import { Activity, Members, TeamStorage, Tokens, Webhooks } from "./tab-code.ts";
import { useAsked } from "./use-asked.ts";

// Here rather than in `tab-code.ts`, which every page loads: only a team on a control plane that bills opens it.
const Plan = later(() => import("./plan.tsx").then((m) => m.Plan));
const Referrals = later(() => import("./referrals.tsx").then((m) => m.Referrals));
// The same, for a control plane that mails.
const Alerts = later(() => import("./alerts.tsx").then((m) => m.Alerts));

export function TeamPage() {
  const { teamTab } = useAsked();
  return (
    <Shell page="team">
      {(me) => {
        // A control plane that does not bill, as every self-hosted one, has no plan to show; one with no mail relay
        // has no addresses to mail alerts to.
        const shown = TEAM_TABS.filter(
          (t) => ((t.id !== "plan" && t.id !== "referrals") || me.bills) && (t.id !== "alerts" || me.mails),
        );
        const tab: TeamTab = shown.some((t) => t.id === teamTab) ? teamTab : "members";
        const tabs = shown.map((t) => ({
          id: t.id,
          label: t.label,
          href: teamHref(t.id),
        }));
        return (
          <div className="grid gap-6">
            <div className="grid gap-1">
              <h1 className="text-2xl font-semibold tracking-tight">Team</h1>
              <p className="text-sm text-muted-foreground">
                Who may sign in, the tokens agents use, where events are sent,{" "}
                {me.mails ? "where alerts are mailed, " : null}
                {me.bills ? "every change made and the plan" : "and every change made"}. Your team&apos;s servers and
                projects are its own: no other team sees them.
              </p>
            </div>
            <TabLinks label="The team's pages" tabs={tabs} current={tab} />
            {tab === "members" ? <Members me={me.login} /> : null}
            {tab === "tokens" ? <Tokens /> : null}
            {tab === "webhooks" ? <Webhooks /> : null}
            {tab === "alerts" ? <Alerts /> : null}
            {tab === "activity" ? <Activity /> : null}
            {tab === "plan" ? <Plan /> : null}
            {tab === "referrals" ? <Referrals /> : null}
            {tab === "storage" ? <TeamStorage /> : null}
          </div>
        );
      }}
    </Shell>
  );
}
