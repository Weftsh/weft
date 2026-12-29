// What a ready deployment's row says of its app (decision 0097), apart from the page so a test can hold it: whether it
// runs, is idle and when it freezes, is frozen until the next visit, is waking, or was stopped by its server and why
// (decision 0185), in the words `weft deployments list` uses; and the servers a production spread across them runs on
// (decision 0178). What a server's row says of its apps is in `server-apps-words.ts`: no page shows both rows, and each
// would carry the other's words.

import type { AppView, RunsOn } from "@weft/sdk";

import { list } from "./running-words.ts";

/** The word a ready deployment's status shows for its app, and how its dot looks. */
export interface AppStatus {
  readonly word: string;
  readonly dot: string;
  readonly text: string;
}

export const APP_STATUS: Record<AppView["state"], AppStatus> = {
  running: { word: "Running", dot: "bg-good", text: "text-muted-foreground" },
  // A ring: still running, but on its way to sleep.
  idle: { word: "Idle", dot: "border-2 border-good", text: "text-muted-foreground" },
  frozen: { word: "Frozen", dot: "border-2 border-muted-foreground", text: "text-muted-foreground" },
  waking: { word: "Waking", dot: "bg-busy animate-pulse motion-reduce:animate-none", text: "text-busy" },
  failed: { word: "Failed", dot: "bg-danger", text: "text-danger" },
};

const minutes = (count: number) => (count === 1 ? "1 minute" : `${count} minutes`);

/** "Idle for 4 minutes: freezes in 11 unless someone opens it.", "Frozen: the next visit wakes it.", or why its server
 * stopped it; nothing for an app that runs or wakes, or an idle one whose server did not say when it freezes. */
export function appNote(app: AppView): string | undefined {
  if (app.state === "failed") return app.why && `${app.why.charAt(0).toUpperCase()}${app.why.slice(1)}.`;
  if (app.state === "frozen") return "Frozen: the next visit wakes it.";
  if (app.state !== "idle") return undefined;
  const { freeze_after_seconds: after, freezes_in_seconds: left } = app;
  if (after === undefined || left === undefined) return undefined;
  const idle = Math.floor((after - Math.min(left, after)) / 60);
  const until = Math.ceil(left / 60);
  const freezes = until === 0 ? "freezes now" : until === 1 ? "freezes within a minute" : `freezes in ${until}`;
  return `Idle for ${minutes(idle)}: ${freezes} unless someone opens it.`;
}

/** Whether visitors are answered by the server itself with the deployment production points at, unless it is behind. */
export const serves = (on: RunsOn) => on.runs_as === "home" || on.runs_as === "serving";

/** "Running on srv_1 and srv_2; srv_3 starting.", its home first, as `weft deployments list` says it; nothing for a
 * production on its home alone. */
export function runsOn(servers: readonly RunsOn[]): string | undefined {
  const serving = servers.filter(serves).map((on) => on.server);
  const others = servers.filter((on) => !serves(on)).map((on) => `${on.server} ${on.runs_as}`);
  if (serving.length === 0 || servers.length < 2) return undefined;
  const running = list(serving);
  return others.length === 0 ? `Running on ${running}.` : `Running on ${running}; ${others.join(", ")}.`;
}
