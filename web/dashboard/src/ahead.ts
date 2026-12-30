// The code a person may need next, fetched once the browser has nothing else to do: of every page, and of every tab and
// form of the one that is open (decision 0042, "Fast by construction"). Itself fetched only then, as no page needs it to
// be drawn.

import { MARKETPLACE_HREF, NETWORKS_HREF, SERVERS_HREF, teamHref } from "./links.ts";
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
  Tokens,
  Variables,
  Webhooks,
} from "./tab-code.ts";

/** Fetches the code of every tab of the page at `url`, and of its forms. */
function tabsOf(url: URL): void {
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

/** Has `prefetch` bring each page's code, and brings that of what is on the page at `here`. */
export function fetchAhead(prefetch: (page: string) => void, here: URL): void {
  for (const page of ["/", "/project/", SERVERS_HREF, NETWORKS_HREF, MARKETPLACE_HREF, teamHref()]) prefetch(page);
  tabsOf(here);
}
