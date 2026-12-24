// Which answers a browser may keep between visits (decision 0263), and what is left out of them. What is not here is
// never kept, so a new operation is not until somebody adds it, having looked at what it answers.

import type { Deployment, MovingOver, Outputs, Project, Server, SessionOperationId, StorageView } from "@weft/sdk";

const whole = <T>(answer: T): T => answer;

/** Without the commands that let Weft in and install it. */
function unlocked({ add_key: _add, install_command: _install, ...server }: Server) {
  return server;
}

/** Without the id of its key. */
function keyless({ access_key_id: _id, ...bucket }: StorageView) {
  return bucket;
}

function untold({ note: _note, ...smoke }: NonNullable<Deployment["smoke"]>) {
  return smoke;
}

function unsaid({ failed: _failed, ...moving }: MovingOver) {
  return moving;
}

/** Without what a program printed, which may be anything: why its build failed, here and on each server that has no build
 * of it, and what Chrome said of its screenshot. */
function quiet({ error: _error, smoke, moving_over, also_moving_over, ...deployment }: Deployment) {
  return {
    ...deployment,
    ...(smoke && { smoke: untold(smoke) }),
    ...(moving_over && { moving_over: unsaid(moving_over) }),
    ...(also_moving_over && { also_moving_over: also_moving_over.map(unsaid) }),
  };
}

function quietly({ production, newest, ...project }: Project) {
  return { ...project, ...(production && { production: quiet(production) }), ...(newest && { newest: quiet(newest) }) };
}

/** What is kept of each operation's answer. */
export const KEPT = {
  "auth.whoami": whole<Outputs["auth.whoami"]>,
  "projects.list": (projects: Outputs["projects.list"]) => projects.map(quietly),
  "projects.get": quietly,
  "servers.list": (servers: Outputs["servers.list"]) => servers.map(unlocked),
  "clouds.list": whole<Outputs["clouds.list"]>,
  "edge.show": whole<Outputs["edge.show"]>,
  "storage.show": ({ bucket, ...rest }: Outputs["storage.show"]) => ({ ...rest, bucket: bucket && keyless(bucket) }),
  "deployments.list": (deployments: Outputs["deployments.list"]) => deployments.map(quiet),
  "uptime.get": whole<Outputs["uptime.get"]>,
  "domains.list": whole<Outputs["domains.list"]>,
  "env.list": whole<Outputs["env.list"]>,
  "jobs.list": whole<Outputs["jobs.list"]>,
  "networks.list": whole<Outputs["networks.list"]>,
} satisfies { readonly [Id in SessionOperationId]?: (answer: Outputs[Id]) => unknown };

export type KeptId = keyof typeof KEPT;

/** What is drawn of a kept answer: the operation's own, but for what is left out. */
export type KeptOutput<Id extends KeptId> = ReturnType<(typeof KEPT)[Id]>;
