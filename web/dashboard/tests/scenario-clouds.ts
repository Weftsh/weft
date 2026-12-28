// The cloud accounts a scenario leaves behind, and what the autoscaler did while it had one (`noClouds` in
// steps/fixtures.ts), as specs/tla/ScenarioClouds.tla has it.

/** Calls the control plane as the operator. */
export type Call = (method: "GET" | "DELETE", path: string) => Promise<unknown>;

/** An entry of the team's activity log. */
export interface Entry {
  readonly at: number;
  readonly by: string;
  readonly what: string;
  readonly done: boolean;
}

// The servers the scenarios asked Weft to remove. It marks one retired and then has the cloud destroy it, and a pass of
// the autoscaler that falls between the two finishes it, and may write so any time after. A step and the clean-up both
// remove servers, so they are remembered here for both. The next scenario's control plane has a log of its own.
const removed = new Set<string>();

/** Says that the scenario removes `server`, so that it does not matter who finishes it. Call it before the removal. */
export function removes(server: string): void {
  removed.add(server);
}

// The servers whose cloud never said whether it made them. For ten minutes Weft removes none of those, nor disconnects
// their account (`NotSaidYet`).
const unanswered = new Set<string>();

/** Says that the answer to making `server` was lost: it and its account end with the scenario's control plane. */
export function unsaid(server: string): void {
  unanswered.add(server);
}

/** Disconnects every cloud account the team has, and removes the servers in it, but where one is `unsaid`. */
export async function clearClouds(call: Call): Promise<void> {
  const clouds = (await call("GET", "/v1/clouds")) as { provider: string; servers: string[] }[];
  for (const { provider, servers } of clouds) {
    if (servers.some((id) => unanswered.has(id))) continue;
    for (const id of servers) {
      removes(id);
      await call("DELETE", `/v1/servers/${id}`);
    }
    await call("DELETE", `/v1/clouds/${provider}`);
  }
}

// "destroyed srv_1 in hetzner", as crates/application/src/server_upkeep.rs writes it.
const finished = ({ what }: Entry) => removed.has(/^destroyed (\S+) in \S+$/.exec(what)?.[1] ?? "");

/** What the autoscaler did since `began`, but for finishing the removal of a server the scenarios removed. */
export async function autoscalerDid(call: Call, began: number): Promise<Entry[]> {
  const log = (await call("GET", "/v1/activity")) as Entry[];
  return log.filter((entry) => entry.by === "autoscaler" && entry.done && entry.at >= began && !finished(entry));
}
