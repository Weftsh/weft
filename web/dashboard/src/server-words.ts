// What a server's row says of it, apart from the page so a test can hold it: how much of its memory its apps set
// aside, and whether another app still fits, which is the first thing to look at when a deploy waits for a server.

import type { KeyRevoked, KeyRotated, Server } from "@weft/sdk";

/** The least an app sets aside (a preview's 256 MB; production takes 512): a server with less free takes no more. */
export const SMALLEST_APP_MB = 256;

const number = new Intl.NumberFormat("en");

export interface Room {
  /** "1,024 MB of 2,048 MB set aside". */
  readonly text: string;
  /** How full it is, from 0 to 1, when its size is known. */
  readonly used?: number;
  /** Not even the smallest app fits: new ones wait for another server. */
  readonly full: boolean;
}

export function roomOn(server: Server): Room | undefined {
  const reserved = `${number.format(server.reserved_mb)} MB`;
  if (server.memory_mb === undefined || server.memory_mb <= 0) {
    return server.reserved_mb > 0
      ? { text: `${reserved} set aside`, full: false }
      : undefined;
  }
  return {
    text: `${reserved} of ${number.format(server.memory_mb)} MB set aside`,
    used: Math.min(1, server.reserved_mb / server.memory_mb),
    full: server.memory_mb - server.reserved_mb < SMALLEST_APP_MB,
  };
}

/** The team's servers: a removed one stays in the API's list, as `weft servers list` shows it, but is the team's no more. */
export function inTeam(servers: readonly Server[]): readonly Server[] {
  return servers.filter((server) => server.status !== "removed");
}

/** What removing a server did, in the words `weft servers remove` uses: what is left to run there, when anything is. */
export function removed(done: {
  readonly id: string;
  readonly taken_off: boolean;
  readonly left?: string | undefined;
}): string {
  if (done.left && done.taken_off)
    return `Removed ${done.id} and took Weft off it. ${done.left}`;
  if (done.left)
    return `Removed ${done.id}: its agent is answered no more. ${done.left}.`;
  return done.taken_off
    ? `Removed ${done.id} and took Weft off it.`
    : `Removed ${done.id}.`;
}

const KINDS: Record<string, string> = {
  prod: "production apps",
  preview: "previews",
  build: "builds",
};

/** "Takes production apps, previews and builds", in that order, from a server's labels. */
export function takes(labels: readonly string[]): string {
  const words = ["prod", "preview", "build"]
    .filter((kind) => labels.includes(kind))
    .map((kind) => KINDS[kind]);
  if (words.length === 0) return "Takes nothing";
  const listed =
    words.length > 1
      ? `${words.slice(0, -1).join(", ")} and ${words.at(-1) ?? ""}`
      : (words[0] ?? "");
  return `Takes ${listed}`;
}

/** What a change to a server's SSH key said: a sentence, and a line to copy (a command to run, or a key to remove)
 * under what to do with it. */
export interface KeySaid {
  readonly text: string;
  readonly caption?: string;
  readonly command?: string;
}

/** The API's `left` (why, then on its own line the key to remove by hand), as a caption and the line to copy. */
function byHand(left: string): Pick<KeySaid, "caption" | "command"> {
  const [why = left, line] = left.split("\n");
  return line ? { caption: why, command: line.trim() } : { caption: why };
}

/** What rotating a server's SSH key did, in the words `weft servers rotate-key` uses. */
export function rotatedKey(done: KeyRotated): KeySaid {
  if (done.add_key) {
    return {
      text: `Made a new SSH key for ${done.id}.`,
      caption:
        "Weft held none to put it on the server with, so add it there by hand:",
      command: done.add_key,
    };
  }
  if (done.left) {
    return {
      text: `Rotated ${done.id}'s SSH key: the new one is on the server, and Weft uses it from now on.`,
      ...byHand(done.left),
    };
  }
  return {
    text: `Rotated ${done.id}'s SSH key: the new one is on the server, checked, and the old one is off it.`,
  };
}

/** What revoking a server's SSH key did, in the words `weft servers revoke-key` uses. */
export function revokedKey(done: KeyRevoked): KeySaid {
  if (done.left) {
    return {
      text: `Weft holds no SSH key for ${done.id} now. Its agent carries on over its own connection.`,
      ...byHand(done.left),
    };
  }
  if (done.taken_off) {
    return {
      text: `Weft holds no SSH key for ${done.id} now, and the key is off the server. Its agent carries on over its own connection.`,
    };
  }
  return { text: `Weft held no SSH key for ${done.id} already.` };
}
