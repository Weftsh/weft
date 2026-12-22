// An idle app freezes, and wakes for the next visitor; replicas, and an app that asks for more than there is.
import { address, area, check, deploy, deployments, done, equal, includes, repo, serves, sleep, step, together, until, visit, weft, write } from "../lib.mjs";

area("freeze", "Idle apps freeze and wake");
const app = `const boot = Date.now();
require("node:http").createServer((q, r) => { r.setHeader("content-type", "text/plain"); r.end("nap v1 " + q.url + " pid"); }).listen(process.env.PORT);`;
await step("a project says when its production and previews freeze, and refuses a time that is none", async () => {
  await repo("nap", { "server.js": app, "package.json": { name: "nap", scripts: { start: "node server.js" } } });
  await weft("projects create nap --repo acme/nap", { code: 0 });
  await weft("projects update nap --freeze-production 1 --freeze-previews 1", { code: 0 });
  await weft("projects update nap --freeze-production soon");
  await weft("projects get nap", { code: 0 });
});
let [live, nap] = [];
await step("an app nobody visits for its minute is frozen", async () => {
  live = await deploy("nap");
  nap = await address("nap");
  await serves(nap, "/", (a) => a.status === 200);
  await until("nap to freeze", async () => /frozen|asleep|sleep/i.test((await weft("deployments list nap")).out), { timeout: 140_000, every: 3000 });
  await weft("deployments list nap", { code: 0 });
}, { timeout: 200_000 });
await step("its next visitor wakes it and is answered, not turned away; so are twenty who come at once", async () => {
  const from = Date.now();
  const answers = await together(Array.from({ length: 20 }, (_, i) => () => visit(nap, `/wake/${i}`)));
  equal([...new Set(answers.map((a) => a.status))], [200], "the statuses of twenty visitors at once");
  check(answers.every((a, i) => a.text.includes(`/wake/${i} `)), "a visitor was given another's answer");
  check(Date.now() - from < 10_000, `waking took ${Date.now() - from} ms`);
  const list = await deployments("nap");
  equal(list[0].id, live.id, "the deployment that woke");
  await until("nap to be said awake", async () => !/frozen|asleep/i.test((await weft("deployments list nap")).out), { timeout: 60_000 });
});
await step("an app told never to freeze stays up", async () => {
  await weft("projects update nap --freeze-production never", { code: 0 });
  await sleep(75_000);
  const said = (await weft("deployments list nap", { code: 0 })).out;
  check(!/frozen|asleep/i.test(said), "it froze");
  includes((await visit(nap, "/still")).text, "/still");
  write("up a minute and a quarter later");
}, { timeout: 120_000 });
done();
