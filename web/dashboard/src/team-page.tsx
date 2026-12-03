"use client";

// The team's page: its members, the tokens that reach its projects, and who changed what. A team is one customer,
// a person or an organisation, and its servers and projects are its own (decision 0041). Which tab is open is in
// the query string; each tab's code loads when it is opened, so the page keeps to its JavaScript budget.

import { TabLinks } from "@weft/ui";
import dynamic from "next/dynamic";
import { useSearchParams } from "next/navigation";

import { isTeamTab, TEAM_TABS, teamHref, type TeamTab } from "./links.ts";
import { Loading } from "./loading.tsx";
import { Shell } from "./session.tsx";

const Members = dynamic(() => import("./members.tsx").then((m) => m.Members), { loading: Loading });
const Tokens = dynamic(() => import("./tokens.tsx").then((m) => m.Tokens), { loading: Loading });
const Activity = dynamic(() => import("./activity.tsx").then((m) => m.Activity), { loading: Loading });

export function TeamPage() {
  const asked = useSearchParams().get("tab");
  const tab: TeamTab = isTeamTab(asked) ? asked : "members";
  const tabs = TEAM_TABS.map((t) => ({ id: t.id, label: t.label, href: teamHref(t.id) }));
  return (
    <Shell page="team">
      {(me) => (
        <div className="grid gap-6">
          <div className="grid gap-1">
            <h1 className="text-2xl font-semibold tracking-tight">Team</h1>
            <p className="text-sm text-muted-foreground">
              Who may sign in, the tokens agents use, and every change made. Your team&apos;s servers and projects are
              its own: no other team sees them.
            </p>
          </div>
          <TabLinks label="The team's pages" tabs={tabs} current={tab} />
          {tab === "members" ? <Members me={me.login} /> : null}
          {tab === "tokens" ? <Tokens /> : null}
          {tab === "activity" ? <Activity /> : null}
        </div>
      )}
    </Shell>
  );
}
