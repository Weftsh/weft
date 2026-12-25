// spread.mjs: which runner walks which areas of a pull request's walk (.github/workflows/walk.yml, decision 0270).
//
//   spread.mjs <steps.txt> <most> <area>...   a JSON list on one line, for each runner its areas with a space between them,
//                                             of at most <most> runners; how long each is thought to take on stderr
//
// <steps.txt> is what a walk of main kept: an area takes as long as its steps there did together. The areas of one runner
// are walked side by side (`wave` in run.sh), so these sums only place them, and say nothing of the minutes a runner takes.
import fs from "node:fs";
import { fileURLToPath } from "node:url";

/** The seconds each area's steps took together, of the areas that have any, in the text of a steps.txt. */
export function timesIn(text) {
  const times = {};
  for (const line of text.split("\n")) {
    const [, area, took] = /^\S+ +(\S+) .* {2}([\d.]+) s$/.exec(line) ?? [];
    if (area) times[area] = (times[area] ?? 0) + Number(took);
  }
  return times;
}

/** `areas` on at most `most` runners: the fewest whose heaviest has no more to do than with the most of them. */
export function spread(areas, times, most) {
  // Tenths of a second, whole, so that the order of an addition changes nothing. One nobody timed counts as the longest.
  const longest = Math.max(1, ...Object.values(times));
  const took = (area) => Math.round((times[area] ?? longest) * 10);
  const byName = [...new Set(areas)].sort();
  const placed = byName.sort((a, b) => took(b) - took(a));
  const on = (count) => {
    const runners = Array.from({ length: count }, () => ({ load: 0, areas: [] }));
    for (const area of placed) {
      const least = runners.reduce((a, b) => (b.load < a.load ? b : a));
      least.load += took(area);
      least.areas.push(area);
    }
    return { end: Math.max(0, ...runners.map((one) => one.load)), parts: runners.map((one) => one.areas) };
  };
  const all = Array.from({ length: Math.min(most, placed.length) }, (_, i) => on(i + 1));
  return all.find((one) => one.end <= all.at(-1).end)?.parts ?? [];
}

if (fs.existsSync(process.argv[1] ?? "") && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [file, most, ...areas] = process.argv.slice(2);
  if (!/^[1-9]\d*$/.test(most ?? "")) {
    console.error("usage: spread.mjs <steps.txt> <most runners> <area>...");
    process.exit(2);
  }
  const times = timesIn(fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "");
  const parts = spread(areas, times, Number(most));
  const says = (area) => `${area} (${times[area] === undefined ? "not timed" : `${Math.round(times[area])} s`})`;
  parts.forEach((part, i) => console.error(`runner ${i + 1}: ${part.map(says).join(", ")}`));
  console.log(JSON.stringify(parts.map((part) => part.join(" "))));
}
