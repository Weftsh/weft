// A team with something of everything the dashboard shows: a project in production on a server of its own, a preview, a
// failed build, a domain, variables, a job, tokens, links, a network and an address for alerts. `dashboard` looks at one
// and uses its forms; `buttons` presses every button of another.
import fs from "node:fs";
import { address, ask, commit, deploy, E, push, put, quietly, repo, until } from "./lib.mjs";
import { chromium } from "./browser.mjs";
import { newcomer, server } from "./team.mjs";
import { confirm } from "./mail.mjs";

/** A visitor of a project on a server that has a certificate: over HTTPS, as a browser is sent on to. */
const visitor = (at, host, path = "/") => ask(`https://${host}:8443${path}`, { to: `${at}:8443`, tls: { ca: fs.readFileSync(`${E}/ca/ca.pem`) }, host: `${host}:8443` });

/** Makes it all for `login`, who adds `member`; the server answers at `at`, an address of this machine's own. */
export async function furnish({ login, member, project, network, name, at }) {
  const own = await newcomer(login);
  await own.weft(`members add ${member}`, { code: 0 });
  await own.weft(`projects create ${project} --repo acme/${project}`, { code: 0 });
  const host = await address(project, { token: own.token });
  const machine = await server(own, { name, address: at, certified: [host] });
  // A project's whole log and full metrics come from its own server's router, over HTTPS, straight to the browser.
  await chromium(`${at}:8443`);
  const app = `require("node:http").createServer((q, r) => { console.log(q.method, q.url); r.setHeader("content-type", "text/plain"); r.end(\`${project} v1 \${q.url}\`); }).listen(process.env.PORT);`;
  const starts = { name: project, scripts: { start: "node server.js" } };
  const work = await repo(project, {
    "server.js": app,
    "package.json": starts,
    "vercel.json": { crons: [{ path: "/api/tick", schedule: "0 5 * * *" }], functions: { "api/*.js": { maxDuration: 10 } }, regions: ["fra1"] },
  }, { message: "Open the gallery" });
  await own.weft(`env set ${project} GREETING`, { code: 0, stdin: "hello" });
  await own.weft(`env set ${project} API_KEY --environment production`, { code: 0, stdin: "sealed-value" });
  const mine = { token: own.token, as: login };
  await deploy(project, [], mine);
  await push(work, project, "main:second");
  put(work, { "server.js": app.replace("v1", "v2") });
  await commit(work, "Hang two more pictures");
  await push(work, project);
  await deploy(project, [], mine);
  await deploy(project, ["--branch", "second"], mine);
  put(work, { "package.json": { ...starts, scripts: { build: "echo the build stops here && exit 1", start: "node server.js" } } });
  await commit(work, "A build that fails");
  await push(work, project, "main:broken");
  await deploy(project, ["--branch", "broken"], { ...mine, status: "failed" });
  await own.weft(`domains add ${project} ${project}.walk.example.edu`, { code: 0 });
  await own.weft(["jobs", "enqueue", project, "--path", "/api/work", "--attempts", "1"], { code: 0 });
  await own.weft(`bypass create ${project}`, { code: 0 });
  await own.weft(`access allow ${project} share-links`, { code: 0 });
  await own.weft(`share ${project} --branch second`, { code: 0 });
  await own.weft(`tokens create --name ${login}-agent --project ${project}`, { code: 0 });
  await own.weft(`networks create ${network}`, { code: 0 });
  await own.weft(`networks add ${network} ${project}`, { code: 0 });
  await own.weft(`alerts add ${login}@example.test`, { code: 0 });
  await quietly(() => confirm(`${login}@example.test`));
  await until(`${project} to answer`, async () => (await visitor(at, host)).text.includes(`${project} v2`), { timeout: 40_000 });
  for (let i = 0; i < 5; i += 1) await quietly(() => visitor(at, host, `/pictures/${i}`));
  return { own, machine, host, visitor: (to = host, path = "/") => visitor(at, to, path) };
}
const tabs = (prefix, at, names) => names.map((t) => [`${prefix}-${t}`, `${at}${at.includes("?") ? "&" : "?"}tab=${t}`]);
/** Every page and tab of the dashboard of a team whose project is `project`. */
export const pages = (project) => [
  ["projects", "/"],
  ...tabs("project", `/project/?name=${project}`, ["deployments", "variables", "domains", "logs", "metrics", "jobs", "access", "settings"]),
  ...tabs("team", "/team/", ["members", "tokens", "alerts", "webhooks", "activity", "storage", "plan"]),
  ["servers", "/servers/"],
  ["networks", "/networks/"],
  ["marketplace", "/marketplace/"],
];
