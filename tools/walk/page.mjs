// page.mjs <out> <log>: a walk on one page, for the run that walked it (the `walk` job of heavy.yml): the counts, then
// each step a person has something to do for. <out> is where the walk was kept, <log> what it printed. Exit 0: no step
// failed; 1: one did, or the walk was stopped; 2: it could not start.
import fs from "node:fs";
import { stepsOf } from "./steps.mjs";
const [out, log] = process.argv.slice(2);
const said = fs.existsSync(log) ? fs.readFileSync(log, "utf8").trimEnd().split("\n") : [];
// The page is Markdown, and a step may say anything.
const plain = (text) => text.replace(/[\\`*_{}[\]<>#|~&]/g, "\\$&");
const steps = stepsOf(out);
const counts = said.findLast((line) => /^\d+ steps in \d+ s: /.test(line));
console.log(counts ?? (steps.length ? "**The walk was stopped before it ended.**" : "**The walk could not start.**"));
// Indented, so that nothing in it ends the block.
if (!counts) console.log(`\nThe last it said:\n\n${said.slice(-30).map((line) => `    ${line}`).join("\n")}`);
const list = (heading, how) => {
  const those = steps.filter((step) => step.how === how);
  if (those.length) console.log(`\n## ${heading}\n\n${those.map((step) => `- **${step.area}**: ${plain(step.said)}`).join("\n")}`);
};
list("Failed", "FAIL");
list("Works now: its `known` mark can go", "ok-now");
list("Not run on this machine", "not-here");
const failed = steps.some((step) => step.how === "FAIL");
process.exitCode = !steps.length ? 2 : failed || !counts ? 1 : 0;
