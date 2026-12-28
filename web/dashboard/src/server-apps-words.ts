// What a server's row says of its apps, in the words `weft servers list` uses, apart from the page so a test can hold it:
// how many are in each state (decision 0097), and how many more fit.

import type { RoomLeft, States } from "@weft/sdk";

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

/** The least an app can be set to: with less free, a server takes no more of any. */
export const LEAST_APP_MB = 128;

/** A whole number as it is read, "1,024", without `Intl`, as in when.ts. */
export function grouped(whole: number): string {
  return String(whole).replace(/\B(?=(\d{3})+$)/g, ",");
}

/** Whether not even an app set to the least memory fits: new ones wait for another server. */
export function isFull(room: RoomLeft): boolean {
  const fitsLess = room.takes_memory === true && (room.free_mb ?? 0) >= LEAST_APP_MB;
  return room.productions === 0 && room.previews === 0 && !fitsLess;
}

function each(count: number, one: string, more: string, mb: number): string {
  return count === 1 ? `1 more ${one} (${mb} MB)` : `${count} more ${more} (${mb} MB each)`;
}

/** "1,800 MB free: room for 3 more productions (512 MB each) or 7 more projects' previews (256 MB each)", or what less
 * there is room for on a server that carries `labels`, as `weft servers list` says it. */
export function fits(room: RoomLeft, labels: readonly string[] = []): string {
  if (isFull(room)) return "full: new apps wait for another server";
  const free = room.free_mb === undefined ? "" : `${grouped(room.free_mb)} MB free: `;
  const productions = each(room.productions, "production", "productions", 512);
  const previews = each(room.previews, "project's previews", "projects' previews", 256);
  if (room.productions === 0 && room.previews === 0) return `${free}room only for an app set to less memory`;
  if (room.previews === 0) return `${free}room for ${productions}`;
  if (room.productions > 0) return `${free}room for ${productions} or ${previews}`;
  return `${free}room for ${previews}${labels.includes("prod") ? ", and no production at 512 MB" : ""}`;
}
