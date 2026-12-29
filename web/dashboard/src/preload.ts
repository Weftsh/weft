// What each page reads, started as soon as it is known: beside the sign-in check when a page opens, and when a link
// to it is pointed at or focused, so its answers, and the code of the tab it opens on, are on their way before it
// draws (decision 0042, "Fast by construction"). A page's components read for themselves all the same: a preload
// that misses only costs a read.

import { type Asked, askedAt } from "./asked.ts";
import {
  Access,
  Activity,
  BuildOutput,
  DeployForm,
  Domains,
  Jobs,
  Logs,
  Members,
  Metrics,
  NetworkCard,
  NewNetwork,
  NewProject,
  RunningList,
  Settings,
  StoppedNotice,
  TeamStorage,
  Tokens,
  Uptime,
  Variables,
  Webhooks,
} from "./tab-code.ts";
import { firstLines } from "./log-read.ts";
import { metricsRead } from "./metrics-periods.ts";
import { preload } from "./use-operation.ts";

function project(name: string, { tab, period }: Asked): void {
  preload("projects.get", { name });
  preload("uptime.get", { name });
  Uptime.preload();
  StoppedNotice.preload();
  // Whether it has a Jobs tab.
  preload("jobs.list", { name });
  switch (tab) {
    case "deployments":
      preload("deployments.list", { name });
      break;
    case "variables":
      preload("env.list", { name });
      // Those it can copy variables from.
      preload("projects.list", {});
      Variables.preload();
      break;
    case "domains":
      preload("domains.list", { name });
      Domains.preload();
      break;
    case "logs":
      preload("logs.get", firstLines(name));
      Logs.preload();
      break;
    case "metrics":
      if (!period.fromServers) preload("metrics.get", metricsRead(name, period));
      Metrics.preload();
      break;
    case "jobs":
      Jobs.preload();
      break;
    case "access":
      preload("access.show", { name });
      preload("bypass.list", { name });
      preload("firewall.show", { name });
      preload("share_links.list", { name });
      preload("networks.list", {});
      Access.preload();
      break;
    case "settings":
      preload("app_key.get", { name });
      // What the project's uptime mail follows where it sets nothing of its own.
      preload("alerts.settings.get", {});
      Settings.preload();
      break;
  }
}

function team({ teamTab }: Asked): void {
  switch (teamTab) {
    case "members":
      preload("members.list", {});
      Members.preload();
      break;
    case "tokens":
      preload("tokens.list", {});
      preload("projects.list", {});
      Tokens.preload();
      break;
    case "webhooks":
      preload("webhooks.list", {});
      Webhooks.preload();
      break;
    case "alerts":
    case "plan":
    case "referrals":
      // The team page loads these, and only where the control plane mails or bills.
      break;
    case "activity":
      preload("activity.list", {});
      Activity.preload();
      break;
    case "storage":
      preload("storage.show", {});
      TeamStorage.preload();
      break;
    default: {
      const unreachable: never = teamTab;
      return unreachable;
    }
  }
}

/** The code of every tab of the page at `url`, and of its forms, for once the browser has nothing else to do. */
export function tabsOf(url: URL): void {
  if (url.pathname === "/") {
    NewProject.preload();
  } else if (url.pathname === "/project/") {
    DeployForm.preload();
    BuildOutput.preload();
    RunningList.preload();
    Variables.preload();
    Domains.preload();
    Logs.preload();
    Metrics.preload();
    Jobs.preload();
    Access.preload();
    Settings.preload();
  } else if (url.pathname === "/networks/") {
    NetworkCard.preload();
    NewNetwork.preload();
  } else if (url.pathname === "/marketplace/") {
    // Marketplace page is a single chunk; catalog and services preload with the page reads.
  } else if (url.pathname === "/team/") {
    Members.preload();
    Tokens.preload();
    Webhooks.preload();
    Activity.preload();
  }
}

/** Starts the reads of the dashboard page at `url`; nothing for any other address. */
export function preloadFor(url: URL): void {
  const asked = askedAt(url);
  switch (url.pathname) {
    case "/":
      preload("projects.list", {});
      preload("servers.list", {});
      break;
    case "/project/": {
      if (asked.name) project(asked.name, asked);
      break;
    }
    case "/servers/":
      preload("servers.list", {});
      preload("clouds.list", {});
      preload("edge.show", {});
      preload("storage.show", {});
      break;
    case "/networks/":
      preload("networks.list", {});
      preload("projects.list", {});
      NetworkCard.preload();
      NewNetwork.preload();
      break;
    case "/marketplace/":
      preload("marketplace.catalog", {});
      preload("marketplace.list", {});
      preload("projects.list", {});
      break;
    case "/team/":
      team(asked);
      break;
  }
}
