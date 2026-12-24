// Every button of the dashboard, pressed by mouse and by keyboard: what it opens, asks and sends. What a page sends is
// caught in the browser (press.mjs), so nothing it asks for happens; that it then does is the `dashboard` area's.
// Covers: web/dashboard/{app,src} web/ui
import { area, done, equal, step, together, write } from "../lib.mjs";
import { close, person, signIn } from "../browser.mjs";
import { furnish, pages } from "../furnished.mjs";
import { caught, every } from "../press.mjs";

area("buttons", "Every button of the dashboard, by mouse and by keyboard", { told: true });
let [own, machine] = [];
const project = "atelier";
const PAGES = pages(project).filter(([name]) => !/activity/.test(name));
await step("a team with something of everything, and a cloud account with a server made in it", async () => {
  ({ own, machine } = await furnish({ login: "bu-own", member: "bu-mem", project, network: "attic", name: "j", at: "127.0.0.10" }));
  await own.weft("clouds connect hetzner --region fsn1 --max-servers 3", { env: { HCLOUD_TOKEN: "walk-hetzner-token" }, code: 0 });
  await own.weft("clouds scaling hetzner off", { code: 0 });
  await own.weft("servers create hetzner", { code: 0 });
  await own.weft(`firewall block ${project} 198.51.100.7`, { code: 0 });
  // Its agent stops, so nothing on a page moves by itself while its buttons are pressed.
  await machine.stop(["running"]);
}, { timeout: 240_000 });
/** A signed-in browser whose writes go nowhere. */
async function opened() {
  const page = await person();
  await signIn(page, "bu-own");
  return { page, writes: await caught(page) };
}
// Three pages' worth at a time: a browser each would have a small machine do nothing but draw.
for (const some of [0, 1, 2, 3, 4, 5, 6].map((i) => PAGES.slice(i * 3, i * 3 + 3)).filter((s) => s.length)) {
  await step(`every button of ${some.map(([name]) => name).join(", ")}: what it opens, asks and sends, by mouse and by keyboard`, async () => {
    const all = await together(some.map(([name, at]) => () => every(name, at, opened, (b) => b.name !== "Feedback" || name === "projects")));
    for (const { said } of all) write(said.join("\n"));
    equal(all.flatMap((a) => a.broken), [], "errors a page threw");
  }, { timeout: 300_000 });
}
await close();
await machine?.die();
done();
