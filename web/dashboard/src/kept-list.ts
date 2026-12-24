// Which answers a browser may keep between visits (decision 0263), and what is left out of them. What is not here is
// never kept, so a new operation is not until somebody adds it, having looked at what it answers.

import type { Outputs, Server, SessionOperationId, StorageView } from "@weft/sdk";

const whole = <T>(answer: T): T => answer;

/** Without the commands that let Weft in and install it. */
function unlocked({ add_key: _add, install_command: _install, ...server }: Server) {
  return server;
}

/** Without the id of its key. */
function keyless({ access_key_id: _id, ...bucket }: StorageView) {
  return bucket;
}

/** What is kept of each operation's answer. */
export const KEPT = {
  "auth.whoami": whole<Outputs["auth.whoami"]>,
  "projects.list": whole<Outputs["projects.list"]>,
  "projects.get": whole<Outputs["projects.get"]>,
  "servers.list": (servers: Outputs["servers.list"]) => servers.map(unlocked),
  "clouds.list": whole<Outputs["clouds.list"]>,
  "edge.show": whole<Outputs["edge.show"]>,
  "storage.show": ({ bucket, ...rest }: Outputs["storage.show"]) => ({ ...rest, bucket: bucket && keyless(bucket) }),
  "deployments.list": whole<Outputs["deployments.list"]>,
  "uptime.get": whole<Outputs["uptime.get"]>,
  "domains.list": whole<Outputs["domains.list"]>,
  "env.list": whole<Outputs["env.list"]>,
  "jobs.list": whole<Outputs["jobs.list"]>,
  "networks.list": whole<Outputs["networks.list"]>,
} satisfies { readonly [Id in SessionOperationId]?: (answer: Outputs[Id]) => unknown };

export type KeptId = keyof typeof KEPT;

/** What is drawn of a kept answer: the operation's own, but for what is left out. */
export type KeptOutput<Id extends KeptId> = ReturnType<(typeof KEPT)[Id]>;
