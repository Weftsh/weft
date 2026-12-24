// What a server's row says of it, apart from the page so a test can hold it: how much of its memory its apps set
// aside, and whether another app still fits, which is the first thing to look at when a deploy waits for a server.

import type {
  BucketKeyHeld,
  Domain,
  KeyRevoked,
  KeyRotated,
  Move,
  Server,
  ServerDrained,
  ServerInstalled,
  ServerUndrained,
} from "@weft/sdk";

import { fits } from "./app-words.ts";
import { stamp } from "./stamp.ts";
import { ago, iso } from "./when.ts";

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
  /** How many more fit, as the API counts them by what the server takes (decision 0097), while any do. */
  readonly fits?: string;
}

export function roomOn(server: Server): Room | undefined {
  const reserved = `${number.format(server.reserved_mb)} MB`;
  if (server.memory_mb === undefined || server.memory_mb <= 0) {
    return server.reserved_mb > 0 ? { text: `${reserved} set aside`, full: false } : undefined;
  }
  const text = `${reserved} of ${number.format(server.memory_mb)} MB set aside`;
  const used = Math.min(1, server.reserved_mb / server.memory_mb);
  const room = server.room;
  if (room) {
    const full = room.productions === 0 && room.previews === 0;
    return full ? { text, used, full } : { text, used, full, fits: fits(room) };
  }
  return { text, used, full: server.memory_mb - server.reserved_mb < SMALLEST_APP_MB };
}

/** When the server was last heard of: made or connected, until its agent first calls. */
export function seenAt(server: Server): number {
  const called = server.status !== "not installed" && server.status !== "provisioning";
  return called ? server.last_seen : server.first_seen;
}

/** When the server was last heard of, in the words its state calls for: how long ago, or, on a list that is old, at
 * what time. The server may have called since, which nobody here has heard, so an age counted on would be made up.
 * `oldNow` is the time now, given for an old list alone: a time from before today carries its day. */
export function seen(server: Server, oldNow: number | undefined, timeZone?: string): string {
  const heard = seenAt(server);
  const when = oldNow === undefined ? ago(heard) : `at ${stamp(heard, oldNow, timeZone)}`;
  if (server.status === "not installed") return `connected ${when}`;
  if (server.status === "provisioning") return `made ${when}`;
  return `last called ${when}`;
}

/** What an offline server's red badge makes a person ask first: whether its apps went down with it. They keep serving
 * while its router answers (decision 0074), and start on the team's other servers once it does not (decision 0177),
 * which takes them off it; one with none on it takes no new ones until it is back. */
export function offlineWords(server: Server): string {
  return server.apps?.length
    ? "Its apps keep serving while its router answers, and start on the team's other servers if it stops. Deploys to them wait until it is back."
    : "It takes no apps until it is back.";
}

/** The team's servers: a removed one stays in the API's list, as `weft servers list` shows it, but is the team's no more. */
export function inTeam(servers: readonly Server[]): readonly Server[] {
  return servers.filter((server) => server.status !== "removed");
}

/** What removing a server did, in the words `weft servers remove` uses: what is left to run there, when anything is,
 * and each custom domain that still pointed at it. */
export function removed(done: {
  readonly id: string;
  readonly taken_off: boolean;
  readonly left?: string | undefined;
  readonly repoint?: readonly Domain[] | undefined;
  readonly bucket_key?: BucketKeyHeld | undefined;
}): string {
  const held = heldKey(done.bucket_key);
  const said =
    done.left && done.taken_off
      ? `Removed ${done.id} and took Weft off it.${held} ${done.left}`
      : done.left
        ? `Removed ${done.id}: its agent is answered no more. ${done.left}.${held}`
        : done.taken_off
          ? `Removed ${done.id} and took Weft off it.${held}`
          : `Removed ${done.id}.${held}`;
  return withRepoint(said, done.id, done.repoint);
}

/** What destroying a server Weft made did, in the words `weft servers destroy` uses. */
export function destroyed(done: {
  readonly id: string;
  readonly provider: string;
  readonly repoint?: readonly Domain[] | undefined;
  readonly bucket_key?: BucketKeyHeld | undefined;
}): string {
  const said = `Destroyed ${done.id} in ${done.provider}.${heldKey(done.bucket_key)}`;
  return withRepoint(said, done.id, done.repoint);
}

/** What to do about the bucket's key a server that left was handed (decision 0063), when it was. */
function heldKey(held: BucketKeyHeld | undefined): string {
  return held ? ` ${held.advice}.` : "";
}

/** `said`, then each custom domain that still pointed at server `id`, which forwarded it to production until now
 * (decision 0071), with the record to change by hand at its DNS provider. */
function withRepoint(said: string, id: string, repoint: readonly Domain[] = []): string {
  const changes = repoint.flatMap((domain) => {
    const records = domain.records ?? [];
    if (records.length === 0) {
      return [
        `${domain.domain} still pointed at ${id}: point its A record at the server production runs on, whose agent has not said its address yet.`,
      ];
    }
    return records.map(
      (record) => `${domain.domain} still pointed at ${id}: point its ${record.type} record at ${record.value}.`,
    );
  });
  return [said, ...changes].join(" ");
}

/** A move under way, and what it waits for now (decision 0071), in the words `weft servers list` uses. */
export function moving(move: Move): string {
  const now =
    move.phase === "booked"
      ? `${move.to} is getting its build`
      : move.phase === "staged"
        ? `${move.from} is handing it over`
        : move.phase === "switched"
          ? `${move.to} is starting it`
          : `${move.from} forwards its requests until its names point at ${move.to}`;
  return `Moving ${move.app} from ${move.from} to ${move.to}: ${now}.`;
}

/** A custom domain a server still forwards after its production moved off it, until its record changes: one
 * sentence per record to make. */
export function forwards(domain: Domain): readonly string[] {
  const records = domain.records ?? [];
  if (records.length === 0) {
    return [
      `Forwards ${domain.domain} until its A record points at the server production runs on, whose agent has not said its address yet.`,
    ];
  }
  return records.map(
    (record) => `Forwards ${domain.domain} until its ${record.type} record points at ${record.value}.`,
  );
}

/** What draining a server began, in the words `weft servers drain` uses, each record to change by hand last. */
export function drained(done: ServerDrained): string {
  const { id, apps, moving: move } = done;
  const began =
    apps === 0
      ? `${id} is draining, and runs no apps.`
      : !move
        ? `${id} is draining: its apps move off it one at a time, and one is moving now.`
        : apps === 1
          ? `Moving ${move.app} from ${move.from} to ${move.to}.`
          : apps === 2
            ? `Moving ${move.app} from ${move.from} to ${move.to}: ${id} is draining, and its other app moves after it.`
            : `Moving ${move.app} from ${move.from} to ${move.to}: ${id} is draining, and its other ${apps - 1} apps move after it, one at a time.`;
  const to = move?.to ?? "the new server";
  const changes = (done.repoint ?? []).flatMap((domain) => {
    const records = domain.records ?? [];
    if (records.length === 0) {
      return [`Point ${domain.domain}'s A record at ${to}'s address, which its agent has not said yet.`];
    }
    return records.map(
      (record) => `Point ${domain.domain}'s ${record.type} record at ${to}'s address, ${record.value}.`,
    );
  });
  return [began, ...changes].join(" ");
}

const KINDS: Record<string, string> = {
  prod: "production apps",
  preview: "previews",
  build: "builds",
};

/** "Takes production apps, previews and builds", in that order, from a server's labels. */
export function takes(labels: readonly string[]): string {
  const words = ["prod", "preview", "build"].filter((kind) => labels.includes(kind)).map((kind) => KINDS[kind]);
  if (words.length === 0) return "Takes nothing";
  const listed = words.length > 1 ? `${words.slice(0, -1).join(", ")} and ${words.at(-1) ?? ""}` : (words[0] ?? "");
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

/** What stopping a drain did, in the words `weft servers undrain` uses. */
export function undrained(done: ServerUndrained): string {
  const { id, moving: move } = done;
  if (!done.was_draining) return `${id} was not draining: it takes apps.`;
  if (!move) return `${id} takes apps again. The apps already moved off it stay moved.`;
  return `${id} takes apps again. ${move.app} still moves to ${move.to}, as it had begun to; nothing more moves off ${id}.`;
}

/** The file Diagnose saves a server's bundle as: named for the server and the day it was made, in UTC as the API's. */
export function diagnosisFile(id: string, madeAt: number): string {
  return `weft-${id}-${iso(madeAt)?.slice(0, 10) ?? "undated"}.json`;
}

/** What Diagnose says once the file is saved. */
export function diagnosed(file: string): string {
  return `Saved ${file}. Send it to support: nothing in it is secret.`;
}
