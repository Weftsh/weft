// The loom the home page and the share picture draw: in weaving, the weft is the thread carried across the
// warp. Here the warp threads are a team's servers and each weft thread is an app, woven across them, with a
// knot where the app runs. Geometry only, computed the same way every build (no randomness), so the picture
// never changes unless the words do; `Loom.astro` and `scripts/share-image.mjs` draw it.

export interface Warp {
  x: number;
  top: number;
  bottom: number;
  label: string;
}

export interface Weft {
  /** The thread's path, a smooth curve over and under the warp. */
  d: string;
  y: number;
  label: string;
  tone: "clay" | "ink" | "olive";
  /** Where the app runs: its knot. */
  knot: { x: number; y: number };
}

export interface Loom {
  width: number;
  height: number;
  warps: Warp[];
  wefts: Weft[];
  /** Crossings where the warp lies over the weft: drawn again on top, so the cloth reads as woven. */
  over: { x: number; y: number }[];
}

const TONES: Weft["tone"][] = ["clay", "ink", "olive"];

/** A small, fixed wobble for crossing `k` of thread `i`, so the threads look laid by hand, not plotted. */
export function wobble(i: number, k: number): number {
  const n = Math.sin((i + 1) * 12.9898 + (k + 1) * 78.233) * 43758.5453;
  return n - Math.floor(n);
}

/** The loom for `servers` (the warp) and `apps` (the weft), in a `width` by `height` box. */
export function loom(servers: string[], apps: string[], width = 560, height = 380): Loom {
  const left = 20;
  const right = width - 20;
  // The threads run as far past the first and last servers on either side.
  const firstWarp = left + 96;
  const lastWarp = right - 96;
  const step = servers.length > 1 ? (lastWarp - firstWarp) / (servers.length - 1) : 0;
  const top = 24;
  const bottom = height - 52;
  const warps = servers.map((label, k) => ({ x: firstWarp + k * step, top, bottom, label }));
  const rowGap = (bottom - top) / (apps.length + 1);
  const over: Loom["over"] = [];
  const wefts = apps.map((label, i) => {
    const y = top + rowGap * (i + 1);
    // Plain weave: each row starts on the other side of the first warp thread from the row above.
    const points = warps.map((warp, k) => {
      const above = (i + k) % 2 === 0;
      const lift = 4 + wobble(i, k) * 3;
      if (!above) over.push({ x: warp.x, y });
      return { x: warp.x, y: y + (above ? -lift : lift) };
    });
    const path = [{ x: left, y }, ...points, { x: right, y: y + (wobble(i, 99) - 0.5) * 4 }];
    let d = `M${round(path[0].x)} ${round(path[0].y)}`;
    for (let n = 1; n < path.length; n++) {
      const [a, b] = [path[n - 1], path[n]];
      const mid = (b.x - a.x) / 2;
      d += ` C${round(a.x + mid)} ${round(a.y)} ${round(b.x - mid)} ${round(b.y)} ${round(b.x)} ${round(b.y)}`;
    }
    // Each app runs on one server: its knot sits on that server's thread.
    const home = warps[i % warps.length];
    const knotY = points[i % points.length]?.y ?? y;
    return { d, y, label, tone: TONES[i % TONES.length], knot: { x: home.x, y: knotY } };
  });
  return { width, height, warps, wefts, over };
}

function round(n: number): number {
  return Math.round(n * 10) / 10;
}
