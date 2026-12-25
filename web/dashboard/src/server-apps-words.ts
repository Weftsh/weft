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
