// Production while its server builds what it was pointed at: tools/e2e/promoted.sh (docs/e2e.md, flow 197), a stack of
// its own on :4830 to :4832 whose visitor asks production ten times a second, read here part by part. `places` promotes
// a preview too, with the app in a container and jobs waiting; this has the build that fails, and the rules meanwhile.
import fs from "node:fs";
import { area, done, E, equal, includes, notHere, step, TREE, until, write } from "../lib.mjs";
import { beside } from "../own-control.mjs";

area("promoted", "Production served while its server builds a promoted preview");
const SCRIPT = `${TREE}/tools/e2e/promoted.sh`;
const parts = [];
/** What visitors were told in one part, each run of the same answer once and in order, and whether each had a 200. */
const told = (part) => {
  const answers = [...part.matchAll(/^ +\d+ x (\d+|no answer:) ?(.*?) +\([\d.]+ s to /gm)].map(([, status, said]) => `${status} ${said.replace(/ at .*/, "")}`);
  const [, asked, good] = /^ +(\d+) asked, (\d+) answered 200$/m.exec(part) ?? [];
  write(`visitors were told: ${answers.join(", then ")}`);
  return [answers, asked === good && Number(asked) > 0];
};
/** A step that reads the part of the script's words whose heading holds `words`. */
const reads = (what, words, fn) => step(what, async () => {
  if (!fs.existsSync(SCRIPT)) notHere("this tree has no tools/e2e/promoted.sh");
  await fn(parts.find((part) => part.split("\n")[0].includes(words)) ?? "");
});

await step("two servers, production's and previews', and a visitor who asks production ten times a second", async () => {
  if (!fs.existsSync(SCRIPT)) notHere("this tree has no tools/e2e/promoted.sh");
  fs.rmSync(`${E}/promoted`, { recursive: true, force: true });
  const script = beside("promoted", "bash", [SCRIPT], { BIN: `${TREE}/target/debug`, W: `${E}/promoted`, PORT: "4830", WEFT_DISK_FLOOR: "1" });
  await until("the script to end", async () => script.exitCode !== null || script.signalCode !== null, { timeout: 400_000 });
  const said = fs.readFileSync(`${E}/walk/promoted.log`, "utf8");
  equal(script.exitCode, 0, `how the script ended (${said.slice(-300)})`);
  parts.push(...said.split(/^== /m).slice(1));
  equal(parts.length, 4, "the parts it walked");
}, { timeout: 420_000 });
await reads("a preview built on the other server is promoted: visitors go from the version before to it, nobody turned away", "is promoted; production runs", (part) => {
  equal(told(part), [["200 shop v1", "200 shop v2"], true], "what visitors were told, and whether all were served");
  includes(part, "has yet to build it; until it has, it goes on serving", "`weft deployments list` meanwhile");
});
await reads("a rollback to a build that is there is served at once", "a rollback", (part) => {
  equal(told(part), [["200 shop v2", "200 shop v1"], true], "what visitors were told, and whether all were served");
});
await reads("a build that fails there is said, with why, and the version before goes on being served", "cannot build it", (part) => {
  equal(told(part), [["200 shop v1"], true], "what visitors were told, and whether all were served");
  includes(part, "could not build it and tries again");
  includes(part, /why: .*refused shop's packages/);
});
await reads("a project made private while that build runs is private at once, not once it ends", "made private", (part) => {
  equal(told(part)[0], ["200 shop v1", "404 No app is deployed"], "what visitors were told");
});
done();
