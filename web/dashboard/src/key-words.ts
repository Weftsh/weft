// The words for Weft's SSH key to a server (decision 0070). Apart from server-words.ts, which comes with the Servers page:
// what says these loads when it is asked for.

import type { KeyRevoked, KeyRotated, ServerInstalled } from "@weft/sdk";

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

/** What becomes of Weft's SSH key after an install, in the words `weft servers install` uses, where the API says so. */
export function keyAfterInstall({ id, keeps_ssh_key: kept }: ServerInstalled): string | undefined {
  if (kept === undefined) return undefined;
  return kept
    ? `Weft keeps its SSH key to ${id}. \`weft servers revoke-key ${id}\` takes it off.`
    : `Weft gives up its SSH key to ${id} once the server's agent has called in, within about a minute. To give Weft a new one later: \`weft servers rotate-key ${id}\`.`;
}

/** What rotating a server's SSH key did, in the words `weft servers rotate-key` uses. */
export function rotatedKey(done: KeyRotated): KeySaid {
  if (done.add_key) {
    return {
      text: `Made a new SSH key for ${done.id}.`,
      caption: "Weft held none to put it on the server with, so add it there by hand:",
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
