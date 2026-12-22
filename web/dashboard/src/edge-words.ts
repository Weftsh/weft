// What the CLI says of the team's edge (`weft edge`, decision 0086), so the page and the terminal say the same, with
// its address and servers between backticks, drawn as code as the page draws ids elsewhere.

import type { Edge } from "@weft/sdk";
import type { Tone } from "@weft/ui";

import { at } from "./when.ts";

/** Short status badge for the Edge address heading: HA standby active vs. single-server (no standby yet). */
export function edgeBadge(edge: Edge | undefined): { label: string; tone: Tone } | undefined {
  if (!edge) return undefined;
  if (edge.ending !== undefined) return { label: "Turning off", tone: "neutral" };
  if (!edge.holder) return { label: "No server available", tone: "bad" };
  if (edge.standby) return { label: "HA standby active", tone: "good" };
  return { label: "Single-server (no standby)", tone: "busy" };
}

/** "held by `srv_1`, with `srv_2` standing by for automatic failover". */
export function held(edge: Edge): string {
  if (!edge.holder) {
    return `held by no server: none in ${edge.cloud} can hold it now, so each app answers at its own server's address until one can`;
  }
  if (edge.standby) {
    return `held by \`${edge.holder}\`, with \`${edge.standby}\` standing by for automatic failover`;
  }
  return `held by \`${edge.holder}\` in single-server mode (no standby yet — automatic failover activates when a second online production server is added)`;
}

/** Where the team's apps answer now: at the edge address and who holds it, at their own servers' while it is being
 * given back, or at their own servers' with what edge mode would give. */
export function standing(edge: Edge | undefined): string {
  if (!edge) {
    return "Each app answers at its own server's address. Edge mode gives every app one permanent address, starting with one online production server and automatically adding failover standby when a second joins.";
  }
  if (edge.ending !== undefined) {
    const when =
      edge.given_back_at === undefined
        ? "two minutes after the last of Weft's names has left it"
        : `at ${at(edge.given_back_at)}, once resolvers have let it go`;
    return `Edge mode is off: every app answers at its own server's address again, and \`${edge.address}\` is given back to ${edge.cloud} ${when}.`;
  }
  return `Every app answers at \`${edge.address}\`, ${held(edge)}.`;
}

/** What turning it on says beside where every app now answers: what is left for the person to do. */
export function turnedOn(edge: Edge): string {
  return `The names Weft publishes move to \`${edge.address}\` within a minute or two: point each custom domain's A record there too.`;
}

/** What turning it off leaves for the person to do: each custom domain whose A record may still be the address, which
 * the provider gives to another customer; undefined with none. */
export function turnedOff(edge: Edge): string | undefined {
  const domains = (edge.repoint ?? []).map((domain) => {
    const values = (domain.records ?? []).map((record) => `\`${record.value}\``).join(" and ");
    const to = values || "the server its production runs on, whose agent has not said its address yet";
    return `Point \`${domain.domain}\` at ${to}.`;
  });
  if (domains.length === 0) return undefined;
  const then = `${edge.cloud} gives \`${edge.address}\` to another customer then. If it is the A record of a custom domain, change that now.`;
  return [then, ...domains].join(" ");
}
