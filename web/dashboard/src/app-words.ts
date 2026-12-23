// What a ready deployment's row says of its app (decision 0097), apart from the page so a test can hold it: whether it
// runs, is idle and when it freezes, is frozen until the next visit, is waking, or was stopped by its server and why
// (decision 0185), in the words `weft deployments list` uses; how many of a server's apps are in each state, and how many more fit on it; and the servers a production spread
// across them runs on (decision 0178).

import type { AppView, Deployment, RoomLeft, RunsOn, States } from "@weft/sdk";

import { source } from "./standing.ts";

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

/** "1 running, 2 frozen"; empty when its server said it serves nothing. */
export function inStates(states: States): string {
  const counts: [number | undefined, string][] = [
    [states.running, "running"],
    [states.idle, "idle"],
    [states.frozen, "frozen"],
    [states.waking, "waking"],
    [states.stopped, "stopped for filling the disk"],
  ];
  return counts
    .filter((pair): pair is [number, string] => (pair[0] ?? 0) > 0)
    .map(([count, state]) => `${count} ${state}`)
    .join(", ");
}

/** "room for 3 more productions or 7 more projects' previews", or that only previews fit, or that new apps wait for
 * another server, as `weft servers list` says it. */
export function fits(room: RoomLeft): string {
  const productions = room.productions === 1 ? "1 more production" : `${room.productions} more productions`;
  const previews = room.previews === 1 ? "1 more project's previews" : `${room.previews} more projects' previews`;
  if (room.productions === 0 && room.previews === 0) return "full: new apps wait for another server";
  if (room.productions === 0) return `room for ${previews}, and no production`;
  if (room.previews === 0) return `room for ${productions}`;
  return `room for ${productions} or ${previews}`;
}

/** What visitors get until production's server has the build of the deployment production points at (decision 0036),
 * named by its branch and commit, as its row is, for no row shows its id; and why the server's last build failed. Where
 * production runs on several servers the others may serve the new one already, so it is only that server's visitors. */
export function movingOver(
  { server, serves, failed }: NonNullable<Deployment["moving_over"]>,
  deployments: readonly Pick<Deployment, "id" | "branch" | "commit">[],
  servers: readonly RunsOn[] = [],
): string {
  const row = deployments.find((d) => d.id === serves);
  const before = row === undefined ? serves : source(row);
  const visitors = servers.length < 2 ? "visitors" : `${server}'s visitors`;
  const until = (end: string) => (before === undefined ? "" : ` Until it ${end}, ${visitors} get ${before}.`);
  return failed === undefined
    ? `Not built on ${server} yet.${until("is")}`
    : `${server} could not build it, and tries again.${until("can")} Why: ${failed}`;
}

/** "Running on srv_1 and srv_2; srv_3 starting.", its home first, as `weft deployments list` says it; nothing for a
 * production on its home alone. */
export function runsOn(servers: readonly RunsOn[]): string | undefined {
  const serves = (on: RunsOn) => on.runs_as === "home" || on.runs_as === "serving";
  const serving = servers.filter(serves).map((on) => on.server);
  const others = servers.filter((on) => !serves(on)).map((on) => `${on.server} ${on.runs_as}`);
  const last = serving.at(-1);
  if (last === undefined || servers.length < 2) return undefined;
  const running = serving.length === 1 ? last : `${serving.slice(0, -1).join(", ")} and ${last}`;
  return others.length === 0 ? `Running on ${running}.` : `Running on ${running}; ${others.join(", ")}.`;
}
