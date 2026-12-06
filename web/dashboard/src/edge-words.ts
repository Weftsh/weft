// What the CLI says of the team's edge (`weft edge`, decision 0086), so the page and the terminal say the same, with
// its address and servers between backticks, drawn as code as the page draws ids elsewhere.

import type { Edge } from "@weft/sdk";

import { at } from "./when.ts";

/** "held by `srv_1`, with `srv_2` standing by". */
export function held(edge: Edge): string {
  if (!edge.holder) {
    return `held by no server: none in ${edge.cloud} can hold it now, so each app answers at its own server's address until one can`;
  }
  return `held by \`${edge.holder}\`, with ${edge.standby ? `\`${edge.standby}\`` : "nothing"} standing by`;
}

/** Where the team's apps answer now: at the edge address and who holds it, at their own servers' while it is being
 * given back, or at their own servers' with what edge mode would give. */
export function standing(edge: Edge | undefined): string {
  if (!edge) {
    return "Each app answers at its own server's address. Edge mode gives every app one address, on two of your servers in a cloud account, that survives either.";
  }
  if (edge.ending !== undefined) {
    const when = edge.given_back_at === undefined ? "once a pass looks" : `at ${at(edge.given_back_at)}`;
    return `Edge mode is off: every app answers at its own server's address again, and \`${edge.address}\` is given back to ${edge.cloud} ${when}, once resolvers have let it go.`;
  }
  return `Every app answers at \`${edge.address}\`, ${held(edge)}.`;
}

/** What turning it on says beside where every app now answers: what is left for the person to do. */
export function turnedOn(edge: Edge): string {
  return `Weft's names point at \`${edge.address}\` now: point each custom domain's A record there too.`;
}
