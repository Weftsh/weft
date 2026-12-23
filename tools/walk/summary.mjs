// The walk's table: every step of every area, its result and why, and the counts.
import fs from "node:fs";
const [out, took] = process.argv.slice(2);
const files = fs.existsSync(`${out}/said`) ? fs.readdirSync(`${out}/said`).sort() : [];
const lines = [];
const counts = {};
for (const file of files) {
  const area = file.replace(/\.txt$/, "");
  for (const line of fs.readFileSync(`${out}/said/${file}`, "utf8").split("\n")) {
    const m = /^\[[^\]]+\] (ok|ok-now|FAIL|known|not-here) +(.*?)( \(([\d.]+) s\))?$/.exec(line);
    if (!m) continue;
    counts[m[1]] = (counts[m[1]] ?? 0) + 1;
    lines.push(`${m[1].padEnd(8)} ${area.padEnd(10)} ${m[2]}  ${m[4] ?? "?"} s`);
  }
}
fs.writeFileSync(`${out}/steps.txt`, lines.join("\n") + "\n");
for (const line of lines.filter((l) => !l.startsWith("ok "))) console.log(line);
console.log(
  `${lines.length} steps in ${took} s: ${counts.ok ?? 0} ok, ${counts.FAIL ?? 0} FAIL, ${counts.known ?? 0} known broken on main, ` +
    `${counts["ok-now"] ?? 0} known broken that now work, ${counts["not-here"] ?? 0} not run here. Every step: ${out}/steps.txt`,
);
if (!lines.length) console.log("nothing was walked");
process.exitCode = counts.FAIL || !lines.length ? 1 : 0;
