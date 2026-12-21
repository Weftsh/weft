// What each page reads, started as soon as it is known: beside the sign-in check when a page opens, and when a link
// to it is pointed at or focused, so its answers, and the code of the tab it opens on, are on their way before it
// draws (decision 0042, "Fast by construction"). A page's components read for themselves all the same: a preload
// that misses only costs a read.

import { isTab, isTeamTab } from "./links.ts";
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
  NewProject,
  RunningList,
  Settings,
  TeamStorage,
  Tokens,
  Variables,
} from "./tab-code.ts";
import { metricsRead, periodOf } from "./metrics-periods.ts";
import { preload } from "./use-operation.ts";

function project(name: string, asked: string | null, hours: string | null): void {
  preload("projects.get", { name });
  preload("uptime.get", { name });
  // Whether it has a Jobs tab.
  preload("jobs.list", { name });
  switch (isTab(asked) ? asked : "deployments") {
    case "deployments":
      preload("deployments.list", { name });
      break;
    case "variables":
      preload("env.list", { name });
      Variables.preload();
      break;
    case "domains":
      preload("domains.list", { name });
      Domains.preload();
      break;
    case "logs":
      Logs.preload();
      break;
    case "metrics":
      if (!periodOf(hours).fromServers) preload("metrics.get", metricsRead(name, hours));
      Metrics.preload();
      break;
    case "jobs":
      Jobs.preload();
      break;
    case "access":
      preload("access.show", { name });
      preload("bypass.list", { name });
      preload("networks.list", {});
      Access.preload();
      break;
    case "settings":
      Settings.preload();
      break;
  }
}

function team(asked: string | null): void {
  switch (isTeamTab(asked) ? asked : "members") {
    case "members":
      preload("members.list", {});
      Members.preload();
      break;
    case "tokens":
      preload("tokens.list", {});
      preload("projects.list", {});
      Tokens.preload();
      break;
    case "activity":
      preload("activity.list", {});
      Activity.preload();
      break;
    case "storage":
      preload("storage.show", {});
      TeamStorage.preload();
      break;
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
  } else if (url.pathname === "/marketplace/") {
    // Marketplace page is a single chunk; catalog and services preload with the page reads.
  } else if (url.pathname === "/team/") {
    Members.preload();
    Tokens.preload();
    Activity.preload();
  }
}

/** Starts the reads of the dashboard page at `url`; nothing for any other address. */
export function preloadFor(url: URL): void {
  const query = url.searchParams;
  switch (url.pathname) {
    case "/":
      preload("projects.list", {});
      break;
    case "/project/": {
      const name = query.get("name");
      if (name) project(name, query.get("tab"), query.get("hours"));
      break;
    }
    case "/servers/":
      preload("servers.list", {});
      preload("clouds.list", {});
      break;
    case "/networks/":
      preload("networks.list", {});
      preload("projects.list", {});
      NetworkCard.preload();
      break;
    case "/marketplace/":
      preload("marketplace.catalog", {});
      preload("marketplace.list", {});
      preload("projects.list", {});
      break;
    case "/team/":
      team(query.get("tab"));
      break;
  }
}
