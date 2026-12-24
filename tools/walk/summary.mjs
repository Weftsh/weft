// The walk's table: every step of every area, its result and why, and the counts.
import fs from "node:fs";
import { stepsOf } from "./steps.mjs";
const [out, took] = process.argv.slice(2);
const steps = stepsOf(out);
const lines = steps.map(({ how, area, said, took }) => `${how.padEnd(8)} ${area.padEnd(10)} ${said}  ${took} s`);
const count = (how) => steps.filter((step) => step.how === how).length;
fs.writeFileSync(`${out}/steps.txt`, lines.join("\n") + "\n");
for (const line of lines.filter((l) => !l.startsWith("ok "))) console.log(line);
console.log(
  `${lines.length} steps in ${took} s: ${count("ok")} ok, ${count("FAIL")} FAIL, ${count("known")} known broken on main, ` +
    `${count("ok-now")} known broken that now work, ${count("not-here")} not run here. Every step: ${out}/steps.txt`,
);
if (!lines.length) console.log("nothing was walked");
process.exitCode = count("FAIL") || !lines.length ? 1 : 0;
