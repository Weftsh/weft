#!/usr/bin/env node
// Takes the README's picture of the dashboard again, docs/images/dashboard-project.png: the Deployments tab of a project
// `shop`, seen by a member called sam, with production and a running preview of each of two branches. Run it when a change
// alters that tab, and look at the picture before it is pushed: it is public.
//
//   node tools/readme-picture.mjs
//
// It takes about a minute, on a stack whose apps have made-up addresses (`START` below), and makes what the picture shows
// there by itself: its own acme/shop in place of the stack's, the project, and sam. All of it is taken away again at the
// end, so that it can be run again. A project `shop` that is there already is left alone, and no picture is taken: where
// a run that was killed left it, `weft projects delete shop` and run it again, which puts the stack's acme/shop back too.
//
// Exit code 0: the picture is written. 2: it is as it was, and the last line says why.
import fs from "node:fs";
import path from "node:path";
import { chromium, close, settled, signIn, watch } from "./walk/browser.mjs";
import { ask, built, check, commit, CP, E, heard, operator, push, put, repo, TREE, until } from "./walk/lib.mjs";
import { Person } from "./walk/team.mjs";

const PICTURE = path.join(TREE, "docs/images/dashboard-project.png");
const [APPS, PREVIEWS] = ["apps.example.com", "preview.example.com"];
const START = `WEFT_PLATFORM_DOMAIN=${APPS} WEFT_PREVIEWS_DOMAIN=${PREVIEWS} bash tools/factory/stack.sh up`;
/** What helps on a stack whose addresses are others. */
const AGAIN = `Next: bash tools/factory/stack.sh down, and then ${START}`;
const MOST_BYTES = 400_000;
/** Oldest first: the list has the newest at its top. */
const PREVIEWED = [
  ["feature/gift-cards", "Let customers pay with a gift card"],
  ["fix/checkout-totals", "Round totals the way the till does"],
];

const refuse = (why) => {
  console.error(`No picture taken, and ${path.relative(TREE, PICTURE)} is as it was: ${why}`);
  process.exitCode = 2;
};
/** A call of the operator's that must work: what it answered. Not by `api`, which keeps the name `shop` for one area of the walk. */
async function ok(method, at, body) {
  const headers = { authorization: `Bearer ${operator()}`, "content-type": "application/json" };
  const answer = await ask(`${CP}${at}`, { method, headers, ...(body && { body: JSON.stringify(body) }) });
  check(answer.status < 300, `${method} ${at}: ${answer.status} ${answer.text.slice(0, 300)}`);
  return answer.text ? answer.json() : undefined;
}

// The stack's own acme/shop, which other flows deploy, stands aside meanwhile.
const STACKS_OWN = [`${E}/git/acme/shop.git`, `${E}/work/shop`];
const aside = (at) => `${at}.not-pictured`;
const setAside = () => STACKS_OWN.filter((at) => fs.existsSync(at)).forEach((at) => fs.renameSync(at, aside(at)));
function putBack() {
  for (const at of STACKS_OWN.filter((one) => fs.existsSync(aside(one)))) {
    fs.rmSync(at, { recursive: true, force: true });
    fs.renameSync(aside(at), at);
  }
}

async function deployed(branch) {
  const { id } = await ok("POST", "/v1/projects/shop/deployments", { branch });
  const { url } = await built("shop", { id });
  await heard("shop", { id });
  return url;
}
/** The shop in production, and its two previews. */
async function furnish() {
  const app = 'require("node:http").createServer((_, answer) => answer.end("shop")).listen(process.env.PORT);\n';
  const work = await repo(
    "shop",
    {
      "package.json": { name: "shop", private: true, scripts: { start: "node server.js" } },
      "server.js": app,
      "vercel.json": { crons: [{ path: "/api/tidy-baskets", schedule: "0 5 * * *" }] },
    },
    { message: "Remember the basket between visits" },
  );
  await deployed("main");
  // The first check of whether production answers comes within a minute: before it the page has no word for that. The
  // previews come after it: one that nobody has opened for a minute is idle, and production never is.
  await until("production to be found up", async () => (await ok("GET", "/v1/projects/shop/uptime")).status === "up", {
    timeout: 90_000,
  });
  for (const [branch, message] of PREVIEWED) {
    put(work, { "server.js": `// ${message}\n${app}` });
    await commit(work, message);
    await push(work, "shop", `HEAD:refs/heads/${branch}`);
    await deployed(branch);
  }
}
/** Sam's page of the shop, cut in the space under its last deployment. */
async function photograph() {
  const context = await (
    await chromium()
  ).newContext({
    viewport: { width: 1280, height: 1200 },
    deviceScaleFactor: 2,
    reducedMotion: "reduce",
    colorScheme: "light",
    locale: "en-GB",
    timezoneId: "UTC",
  });
  const page = await context.newPage();
  watch(page);
  await signIn(page, "sam");
  await page.goto(new URL("/project/?name=shop", page.url()).href);
  const rows = page.locator("li:has([data-deploy-header])");
  await rows.nth(2).waitFor();
  await page.mouse.move(0, 0);
  await settled(page);
  const said = await rows.allInnerTexts();
  const wanted = [...PREVIEWED.map(([branch]) => branch).reverse(), "main"];
  check(
    said.length === 3 && wanted.every((branch, i) => said[i].startsWith("Running") && said[i].includes(branch)),
    `the page does not show ${wanted.join(", ")}, each running: ${said.join(" / ")}`,
  );
  check(!page.met.length, `the page met ${page.met.join("; ")}`);
  const addresses = (
    await page.locator("main a[href^=http]").evaluateAll((links) => links.map((a) => new URL(a.href).hostname))
  ).filter((host) => host !== "127.0.0.1");
  check(
    addresses.length && addresses.every((host) => host.endsWith(`.${APPS}`) || host.endsWith(`.${PREVIEWS}`)),
    `an address is not a made-up one: ${addresses.join(", ")}. ${AGAIN}`,
  );
  const last = await rows.nth(2).boundingBox();
  return page.screenshot({
    clip: { x: 0, y: 0, width: 1280, height: Math.round(last.y + last.height + 24) },
    animations: "disabled",
  });
}

async function take() {
  const mine = { project: false, sam: false };
  try {
    const { members } = await ok("GET", "/v1/members");
    await ok("POST", "/v1/projects", { name: "shop", repo: "acme/shop" });
    mine.project = true;
    // Only one run has the project: what stands aside now, one that was killed has left.
    putBack();
    setAside();
    mine.sam = !members.some(({ login }) => login === "sam");
    if (mine.sam) await ok("POST", "/v1/members", { login: "sam" });
    // Whoever a team has asked says yes on a page of its own, ahead of the dashboard.
    const sam = new Person("sam");
    const asked = await sam.signIn();
    if (new URL(asked.url).pathname === "/v1/auth/join") await sam.answers(asked);
    await furnish();
    return await photograph();
  } finally {
    await close();
    if (mine.project) putBack();
    if (mine.sam) await ok("DELETE", "/v1/members/sam");
    if (mine.project) await ok("DELETE", "/v1/projects/shop");
  }
}

/**
 * Where the stack's previews are, as its control plane says when it starts: its API names the apps' domain alone.
 * Nothing where it does not say; `photograph` looks at the addresses all the same.
 */
function previewsOf() {
  const log = `${E}/cp.log`;
  return fs.existsSync(log) ? /^previews at ([^\s,]+)/m.exec(fs.readFileSync(log, "utf8"))?.[1] : undefined;
}
/** Where the stack's apps are; nothing where no stack answers. */
const stands = async () => (await ok("GET", "/v1/me")).apps_domain;
const domain = await stands().catch(() => undefined);
const previews = domain && previewsOf();
if (!domain) {
  refuse(`no stack answers. Next: ${START}`);
} else if (domain !== APPS || (previews && previews !== PREVIEWS)) {
  refuse(`the stack's apps are at ${domain}${previews ? `, and its previews at ${previews}` : ""}. ${AGAIN}`);
} else {
  try {
    const picture = await take();
    check(picture.length <= MOST_BYTES, `the new one is ${picture.length} bytes, over ${MOST_BYTES}`);
    fs.writeFileSync(`${PICTURE}.new`, picture);
    fs.renameSync(`${PICTURE}.new`, PICTURE);
    console.log(`Written: ${path.relative(TREE, PICTURE)}, ${picture.length} bytes. Next: look at it`);
  } catch (error) {
    refuse(error.message);
  }
}
process.exit();
