// What every step of a walk came to, as its areas said it.
import fs from "node:fs";

/** Every step of the walk kept in `out`: its result, its area, what it is and what it said, and how long it took. */
export function stepsOf(out) {
  const files = fs.existsSync(`${out}/said`) ? fs.readdirSync(`${out}/said`).sort() : [];
  return files.flatMap((file) =>
    fs.readFileSync(`${out}/said/${file}`, "utf8").split("\n").flatMap((line) => {
      const m = /^\[[^\]]+\] (ok|ok-now|FAIL|known|not-here) +(.*?)( \(([\d.]+) s\))?$/.exec(line);
      return m ? [{ how: m[1], area: file.replace(/\.txt$/, ""), said: m[2], took: m[4] ?? "?" }] : [];
    }),
  );
}
