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

type Behind = NonNullable<Deployment["moving_over"]>;

/** Whether visitors are answered by the server itself with the deployment production points at, unless it is behind. */
const serves = (on: RunsOn) => on.runs_as === "home" || on.runs_as === "serving";

/** "srv_1", "srv_1 and srv_2", "srv_1, srv_2 and srv_3". */
const listed = (names: readonly string[]) =>
  names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;

/** What visitors get until each of production's servers that is `behind` has the build of the deployment production
 * points at (decision 0036), named by its branch and commit, as its row is, for no row shows its id; and why a server's
 * last build failed. Servers that say the same are told of together. It is only those servers' visitors where another of
 * the `servers` production runs on serves the new one, or where the servers behind say different things. */
export function movingOver(
  behind: readonly Behind[],
  deployments: readonly Pick<Deployment, "id" | "branch" | "commit">[],
  servers: readonly RunsOn[] = [],
): string {
  const alike = new Map<string, Behind[]>();
  for (const over of behind) {
    const said = JSON.stringify([over.serves, over.failed]);
    alike.set(said, [...(alike.get(said) ?? []), over]);
  }
  const elsewhere = servers.some((on) => serves(on) && !behind.some((over) => over.server === on.server));
  const everyone = alike.size === 1 && !elsewhere;
  return [...alike.values()]
    .map((group) => stillOnTheOneBefore(group, deployments, everyone))
    .map((said, at, all) => (at < all.length - 1 && !said.endsWith(".") ? `${said}.` : said))
    .join(" ");
}

/** The words for servers that serve the same deployment meanwhile, and whose last build failed for the same reason. */
function stillOnTheOneBefore(
  group: readonly Behind[],
  deployments: readonly Pick<Deployment, "id" | "branch" | "commit">[],
  everyone: boolean,
): string {
  const names = group.map((over) => over.server);
  const { serves: id, failed } = group[0] ?? {};
  const row = deployments.find((d) => d.id === id);
  const before = row === undefined ? id : source(row);
  const visitors = everyone ? "visitors" : `${listed(names.map((name) => `${name}'s`))} visitors`;
  const until = (end: string) => (before === undefined ? "" : ` Until ${end}, ${visitors} get ${before}.`);
  if (failed === undefined) return `Not built on ${listed(names)} yet.${until("it is")}`;
  const [tries, can] = names.length === 1 ? ["tries", "it can"] : ["try", "they can"];
  return `${listed(names)} could not build it, and ${tries} again.${until(can)} Why: ${failed}`;
}

/** "Running on srv_1 and srv_2; srv_3 starting.", its home first, as `weft deployments list` says it; nothing for a
 * production on its home alone. */
export function runsOn(servers: readonly RunsOn[]): string | undefined {
  const serving = servers.filter(serves).map((on) => on.server);
  const others = servers.filter((on) => !serves(on)).map((on) => `${on.server} ${on.runs_as}`);
  if (serving.length === 0 || servers.length < 2) return undefined;
  const running = listed(serving);
  return others.length === 0 ? `Running on ${running}.` : `Running on ${running}; ${others.join(", ")}.`;
}
