// The name at the end of every page, woven: "Weft" in plain weave, a warp thread to each column and a weft thread to
// each row, one cell a thread wide and high. Geometry only, the same on every build; `WovenName.astro` draws it, and
// `scripts/woven-name.ts` moves what is drawn. Two patterns, so that a phone has a coarser, taller cloth of its own and
// not the wide one made small.

import { wobble } from "./loom.ts";

export interface Pattern {
  columns: number;
  /** Threads of room above the word, for its loose ends. */
  room: number;
  /** How far up the longest loose end may go. */
  reach: number;
  /** Each row from the top: `from-to` in columns, `to` not included. An empty row is one with no letter in it. */
  rows: string[];
}

export type Tone = "clay" | "olive" | "bone";

export interface Weave {
  width: number;
  height: number;
  rows: number;
  /**
   * The warp, a run of thread for each stretch of a letter: drawn under the weft, and again over it in every other
   * cell. First the runs that begin over the weft, then those that begin under it.
   */
  warp: [string, string];
  wefts: { tone: Tone; d: string }[];
  /** The warp's loose ends above the word, fading as they go up. */
  ends: { opacity: number; d: string }[];
}

/** Where each third of a loose end is, from the cloth up, and how much of it shows. */
const FADE = [0.4, 0.2, 0.08];

export function weave({ columns, room, reach, rows }: Pattern): Weave {
  const cloth = rows.map((row) =>
    row
      .split(" ")
      .filter(Boolean)
      .map((run) => run.split("-").map(Number) as [number, number]),
  );
  const woven = (r: number, c: number) => cloth[r]?.some(([from, to]) => c >= from && c < to) ?? false;

  const wefts: Record<Tone, string> = { clay: "", olive: "", bone: "" };
  cloth.forEach((runs, r) => {
    for (const [from, to] of runs) {
      let start = from;
      for (let c = from + 1; c <= to; c++) {
        const tone = toneOf(r, start, columns);
        if (c < to && toneOf(r, c, columns) === tone) continue;
        wefts[tone] += `M${start} ${room + r + 0.5}h${c - start}`;
        start = c;
      }
    }
  });

  const warp: Weave["warp"] = ["", ""];
  const ends = FADE.map((opacity) => ({ opacity, d: "" }));
  for (let c = 0; c < columns; c++) {
    let first = true;
    for (let r = 0; r < rows.length; r++) {
      if (!woven(r, c) || woven(r - 1, c)) continue;
      let to = r + 1;
      while (woven(to, c)) to++;
      // Where row and column add up to an even number, the weft lies on top.
      warp[(r + c) % 2 === 0 ? 1 : 0] += `M${c + 0.5} ${room + r}v${to - r}`;
      if (first) {
        // To half a thread, which nobody sees and which halves what the ends add to a page.
        const third = Math.round(((reach * (0.35 + 0.65 * wobble(c, 3))) / FADE.length) * 2) / 2;
        ends.forEach((end, i) => (end.d += `M${c + 0.5} ${room + r - third * (i + 1)}v${third}`));
      }
      first = false;
    }
  }
  const tones = (Object.keys(wefts) as Tone[]).map((tone) => ({ tone, d: wefts[tone] }));
  return { width: columns, height: room + rows.length, rows: rows.length, warp, wefts: tones, ends };
}

/** Clay at the W, more and more bone and olive towards the t, in stretches as a weaver changes thread. */
function toneOf(r: number, c: number, columns: number): Tone {
  const n = wobble(r * 3 + 7, Math.floor(c / (6 + wobble(r, 1) * 10)));
  if (n >= (c / columns) * 1.25 - 0.2) return "clay";
  return wobble(r, 9) < 0.3 ? "olive" : "bone";
}

// Made once from Newsreader's "Weft", so that no page needs a font or a picture for it.

export const WIDE: Pattern = {
  columns: 192,
  room: 16,
  reach: 17,
  rows: `
155-166
152-169
149-170
3-26 46-51 71-90 148-171
2-26 45-51 70-91 146-171
2-26 45-52 70-91 145-171
2-26 45-52 70-91 144-152 159-171
5-24 44-52 73-88 143-150 161-171
8-20 44-53 76-86 142-149 162-170
9-19 44-53 78-84 141-148 163-169
10-19 43-54 78-84 141-147
10-19 43-54 77-83 140-147
10-19 42-54 77-83 140-147
10-20 42-55 77-83 139-146
11-20 42-55 77-83 139-146
11-20 41-55 76-82 138-146
11-20 41-56 76-82 138-146
11-21 41-56 76-82 138-146
12-21 40-46 47-57 76-82 138-146 172-174
12-21 40-46 48-57 76-82 138-146 171-175
12-21 40-45 48-57 75-81 138-146 170-175
12-21 39-45 48-58 75-81 137-146 169-175
13-22 39-45 49-58 75-81 137-146 167-175
13-22 38-44 49-59 75-81 137-146 166-175
13-22 38-44 50-59 75-80 104-114 137-146 165-175
13-22 38-43 50-59 74-80 101-116 136-159 163-189
14-23 37-43 50-60 74-80 99-118 133-159 162-188
14-23 37-43 51-60 74-80 98-119 130-158 161-188
14-23 37-42 51-60 74-79 96-120 130-158 161-188
14-23 36-42 51-61 73-79 95-105 111-121 130-158 162-188
14-24 36-42 52-61 73-79 94-103 113-122 132-158 164-187
15-24 36-41 52-62 73-79 94-102 114-122 137-146 166-175
15-24 35-41 53-62 73-78 93-101 114-123 137-146 166-175
15-24 35-40 53-62 73-78 92-100 115-123 137-146 166-175
15-25 34-40 53-63 72-78 92-100 115-124 137-146 166-175
16-25 34-40 54-63 72-78 91-99 116-124 137-146 166-175
16-25 34-39 54-64 72-78 91-99 116-124 137-146 166-175
16-25 33-39 55-64 72-77 91-98 116-125 137-146 166-175
16-25 33-39 55-64 71-77 90-125 137-146 166-175
17-26 33-38 55-65 71-77 90-125 137-146 166-175
17-26 32-38 56-65 71-77 90-125 137-146 166-175
17-26 32-37 56-65 71-76 90-125 137-146 166-175
17-26 32-37 56-66 71-76 90-125 137-146 166-175
18-27 31-37 57-66 70-76 90-98 137-146 166-175
18-27 31-36 57-67 70-76 90-98 137-146 166-175
18-27 30-36 58-67 70-75 89-98 137-146 166-175
18-27 30-36 58-67 70-75 89-98 137-146 166-175`.split("\n"),
};

export const NARROW: Pattern = {
  columns: 72,
  room: 12,
  reach: 14,
  rows: `59-60
56-62
18-19 55-63
2-11 18-20 27-34 54-63
2-11 17-20 26-34 53-63
2-11 17-20 27-34 53-57 59-63
3-10 17-21 28-33 52-56 59-63
4-8 17-21 29-32 52-55 60-63
5-8 17-21 29-32 52-55
5-9 16-21 29-32 51-55
5-9 16-21 29-32 51-54
5-9 16-22 29-31 51-54
5-9 16-22 29-31 51-54
5-9 16-22 28-31 51-54 63-65
5-9 15-22 28-31 51-54 62-65
5-9 15-18 19-23 28-31 51-54 62-65
6-10 15-18 19-23 28-31 40-41 51-54 61-65
6-10 15-17 19-23 28-31 38-43 50-59 60-70
6-10 15-17 19-23 28-31 37-44 49-59 60-70
6-10 14-17 19-23 28-30 36-45 48-70
6-10 14-17 20-24 28-30 36-45 48-70
6-10 14-17 20-24 27-30 35-39 42-46 48-59 60-69
6-10 14-16 20-24 27-30 35-38 42-46 50-54 61-65
7-10 14-16 20-24 27-30 34-38 43-46 51-54 61-65
7-11 13-16 20-24 27-30 34-37 43-46 51-54 61-65
7-11 13-16 21-25 27-30 34-37 43-47 51-54 61-65
7-11 13-16 21-25 27-30 34-47 51-54 61-65
7-11 13-15 21-25 27-29 34-47 51-54 61-65
7-11 13-15 21-25 27-29 34-47 51-54 61-65
7-11 12-15 21-25 27-29 33-47 51-54 61-65
7-11 12-15 22-29 33-37 51-54 61-65
8-11 12-15 22-29 33-37 51-54 61-65
8-14 22-29 33-37 51-54 61-65
8-14 22-29 33-37 51-54 61-65
8-14 22-28 34-37 51-54 61-65
8-14 23-28 34-38 51-54 61-65
8-14 23-28 34-38 51-54 61-65
8-13 23-28 34-38 51-54 61-65
9-13 23-28 34-39 45-47 51-54 61-65
9-13 24-28 35-40 45-47 51-54 61-65
9-13 24-28 35-47 51-54 61-70
9-13 24-28 35-46 50-55 62-70
9-12 24-27 36-46 49-57 62-70`.split("\n"),
};
