// Outbound webhooks (decision 0209): an address of a team's that Weft tells of its deploys and servers, from the CLI,
// from an agent over MCP and from the Team page's Webhooks tab. Its secret is shown once, and nobody outside the team
// sees or changes it.
// Covers: crates/*/src/{webhooks,webhook_events,webhook_sign,webhook_url} crates/application/src/webhooks_deliver
// Covers: crates/contracts/src/catalog_webhooks crates/adapters/*/src/{webhooks,webhook_outbox} bins/cli/src/webhooks
// Covers: web/dashboard/src/webhooks web/sdk/src/{webhook-events,webhook-operations,webhook-types}
// Covers: tools/walk/receiver.mjs
import { api, area, check, deploy, done, equal, includes, lacks, put, quietly, commit, push, repo, run, settledLists, step, until, write } from "../lib.mjs";
import { close, person, settled, shot, sideways, signIn, statusLines, words } from "../browser.mjs";
import { removing, reveal } from "../forms.mjs";
import { agentWith } from "../over-mcp.mjs";
import { receiver, signedWith, TOLD } from "../receiver.mjs";
import { newcomer, server } from "../team.mjs";

area("webhooks", "Webhooks of a team's own: named, shown once, tested, delivered, rotated, removed");
// A delivery is tried within half a minute of being due, so an answer to one takes that long.
const OUTBOX = 50_000;
/** Named by its address, whose name this machine alone knows, for 127.0.0.1 (own-view.sh). */
const INSIDE = "https://inside.walk.example:9443/hook";
let [ann, machine, first] = [];
const secrets = [];
/** A secret as it was shown, kept to be looked for where it must not be. */
const shown = (text) => {
  const [secret, ...more] = [...text.matchAll(/whsec_[A-Za-z0-9+/=]+/g)].map((m) => m[0]);
  check(secret && !more.some((m) => m !== secret), `it shows ${secret ? "two secrets" : "no secret"}`);
  secrets.push(secret);
  return secret;
};
const never = (text, where) => secrets.forEach((secret) => lacks(text, secret.slice(6), where));
const deliveries = async (id, options = {}) => (await ann.weft(["--json", "webhooks", "deliveries", id], { code: 0, ...options })).json();
/** What a list of deliveries comes to: how many of each event there are, whatever their order and tries. */
const events = (list) => [...new Set(list.map((d) => d.event))].sort();

await step("an address is named with the events it is told of, and its secret is shown then and never again", async () => {
  ann = await newcomer("wh-ann");
  await ann.weft("webhooks", { code: 0 });
  const made = await ann.weft(["webhooks", "create", "--url", INSIDE, "--event", "deploy.started", "--event", "deploy.succeeded", "--event", "deploy.failed", "--event", "server.offline"], { code: 0 });
  first = /whook_\w+/.exec(made.out)[0];
  shown(made.out);
  never((await ann.weft("webhooks", { code: 0 })).all, "the list");
  never((await ann.weft(["--json", "webhooks", "show", first], { code: 0 })).all, "the webhook, shown");
  never((await api("GET", "/v1/activity", { token: ann.token, who: "wh-ann", short: () => "the activity log" })).text, "the activity log");
});
await step("an address inside a server's own network, over plain HTTP or with a password in it is refused, as is an event there is not", async () => {
  for (const url of ["http://hooks.walk.example/weft", "https://127.0.0.1/hook", "https://10.0.0.8/hook", "https://169.254.169.254/latest/meta-data/", "https://[::1]/hook", "https://[::ffff:127.0.0.1]/hook", "https://someone:word@hooks.walk.example/weft"]) {
    const ran = await ann.weft(["webhooks", "create", "--url", url, "--event", "deploy.failed"]);
    check(ran.code !== 0, `${url} was taken`);
  }
  // One that leads nowhere is refused as it is named and as it is changed to, and says what to change.
  for (const [url, why] of [["https://localhost/hook", "not a private or local address"], ["https://app.localhost:8443/hook", "not a private or local address"], ["https://hooks.walk.example:0/hook", "its port is a number from 1 to 65535"], ["https://shop:pa/ss@hooks.walk.example/hook", "with no username or password"], ["https://hooks.walk.example\u00a0/hook", "a character that cannot be seen"], ["\u00a0https://hooks.walk.example/hook?to=a@b.example", "a character that cannot be seen"]]) {
    for (const words of [["create", "--event", "deploy.failed"], ["update", first]]) {
      includes((await ann.weft(["webhooks", ...words, "--url", url], { code: 3 })).all, why, `the refusal of ${url}`);
    }
  }
  await ann.weft(["webhooks", "create", "--url", "https://hooks.walk.example/weft", "--event", "deploy.sneezed"], { code: 3 });
  await ann.weft(["webhooks", "create", "--url", "https://hooks.walk.example/weft"], { code: 2 });
  equal((await ann.weft("--json webhooks", { code: 0 })).json().map((h) => h.url), [INSIDE], "webhooks");
});
await step("an address IANA keeps for something else than the public internet is refused, written as IPv4 or inside IPv6", async () => {
  const kept = ["100.64.0.1", "192.0.0.8", "192.0.2.10", "198.18.0.1", "198.51.100.4", "203.0.113.9", "240.0.0.1", "0.0.0.0", "[64:ff9b::7f00:1]", "[64:ff9b:1::1]", "[2002:7f00:1::]", "[100::1]", "[2001:db8::1]", "[fc00::1]", "[fe80::1]", "[::]", "[5f00::1]", "[3fff::1]"];
  const taken = [];
  for (const host of kept) {
    const ran = await quietly(() => ann.weft(["webhooks", "create", "--url", `https://${host}/hook`, "--event", "deploy.failed"]));
    if (ran.code !== 0) continue;
    taken.push(host);
    await quietly(() => ann.weft(["webhooks", "delete", /whook_\w+/.exec(ran.out)[0]], { code: 0 }));
  }
  equal(taken, [], "addresses taken that lead nowhere public");
  write(`${kept.length} refused`);
});
await step("a test is queued and tried, and a name that leads inside a network is never called", async () => {
  await ann.weft(["webhooks", "test", first], { code: 0 });
  await ann.weft(["webhooks", "test", first, "--event", "server.offline"], { code: 0 });
  await ann.weft(["webhooks", "test", first, "--event", "deploy.sneezed"], { code: 3 });
  const tried = await until("both to be tried", async () => { const list = await deliveries(first); return list.length === 2 && list.every((d) => d.tries > 0 && d.last_error) && list; }, { timeout: OUTBOX, every: 1500 });
  for (const one of tried) includes(one.last_error ?? "", "private", `why ${one.event} was not delivered`);
  await ann.weft(["webhooks", "deliveries", first], { code: 0 });
});
await step("a test is an event the webhook asked for; an address longer than one may be, and an event nothing sends yet, are refused", async () => {
  const made = await ann.weft(["webhooks", "create", "--url", "https://inside.walk.example:9443/other", "--event", "server.offline"], { code: 0 });
  shown(made.out);
  const id = /whook_\w+/.exec(made.out)[0];
  try {
    await ann.weft(["webhooks", "test", id], { code: 0 });
    equal(events(await deliveries(id)), ["server.offline"], "what a test of it sends");
    for (const [what, ...asked] of [
      ["an address of 2,049 characters", "--url", `https://hooks.walk.example/${"a".repeat(2048)}`, "--event", "deploy.failed"],
      ["backup.completed", "--url", "https://hooks.walk.example/weft", "--event", "backup.completed"],
    ]) {
      const ran = await quietly(() => ann.weft(["webhooks", "create", ...asked]));
      if (ran.code === 0) await quietly(() => ann.weft(["webhooks", "delete", /whook_\w+/.exec(ran.out)[0]], { code: 0 }));
      equal(ran.code, 3, what);
    }
  } finally {
    await ann.weft(["webhooks", "delete", id], { code: 0 });
  }
});
await step("one added before an address was held to today's rules stays: it is listed, shown, turned off, turned on and removed as any other", async () => {
  const old = {
    "a reserved address": "https://192.0.0.8/hook",
    "one inside IPv6": "https://[64:ff9b::7f00:1]/hook",
    "a query of 3,000 characters": `https://hooks.walk.example/hook?${"a".repeat(3000)}`,
    "a space in its path": "https://hooks.walk.example/a b",
    "a backtick in its path": "https://hooks.walk.example/`a`",
    "the name localhost": "https://localhost/hook",
    "port 0": "https://hooks.walk.example:0/hook",
  };
  // Each is one that an earlier release took (its `WebhookUrl::parse`); a form none took is no webhook's.
  const failed = [];
  for (const [what, url] of Object.entries(old)) {
    const made = await quietly(() => ann.weft(["webhooks", "create", "--url", "https://hooks.walk.example/before", "--event", "deploy.failed"], { code: 0 }));
    shown(made.out);
    const id = /whook_\w+/.exec(made.out)[0];
    // As a release before kept it.
    await quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", `UPDATE webhook_endpoints SET url = '${url}' WHERE id = '${id}'`], { code: 0 }));
    write(`a webhook at ${what}`);
    const does = async (words, holds) => {
      const ran = await ann.weft(["--json", "webhooks", ...words], { short: (text) => settledLists(text.replaceAll("a".repeat(3000), "a{3000}")) });
      if (ran.code !== 0 || !holds(ran)) failed.push(`${what}: weft webhooks ${words.join(" ").replace(id, "<id>")}: ${ran.code} ${ran.all.slice(0, 160)}`);
    };
    await does([], (ran) => ran.json().length === 2 && ran.json().some((h) => h.id === id && h.url === url));
    await does(["show", id], (ran) => (ran.json().webhook ?? ran.json()).url === url);
    await does(["update", id, "--enabled", "off"], (ran) => (ran.json().webhook ?? ran.json()).enabled === false);
    await does(["update", id, "--enabled", "on", "--event", "server.offline"], (ran) => (ran.json().webhook ?? ran.json()).enabled === true);
    await does(["delete", id], () => true);
    equal((await quietly(() => ann.weft("--json webhooks"))).code, 0, "the list, once it is gone");
  }
  equal(failed, [], "what did not work as before");
});
const hook = async (path, ...asked) => {
  const made = await ann.weft(["webhooks", "create", "--url", `${TOLD}${path}`, ...asked.flatMap((event) => ["--event", event])], { code: 0 });
  return { id: /whook_\w+/.exec(made.out)[0], secret: shown(made.out) };
};
let [told, ok] = [];
await step("a delivery reaches an address on the internet, signed as Standard Webhooks says; one refused is sent again, and one sent elsewhere or kept waiting is not taken", async () => {
  told = await receiver({
    "/flaky": (_, r, before) => r.writeHead(before === 0 ? 503 : 200).end("later"),
    "/moved": (_, r) => r.writeHead(307, { location: `${TOLD}/elsewhere` }).end(),
    "/slow": () => {},
  });
  ok = await hook("/ok", "deploy.succeeded");
  const others = { flaky: await hook("/flaky", "deploy.failed"), moved: await hook("/moved", "deploy.failed"), slow: await hook("/slow", "deploy.failed") };
  for (const { id } of [ok, ...Object.values(others)]) await ann.weft(["webhooks", "test", id], { code: 0 });
  const one = await until("it to arrive", async () => told.to("/ok")[0], { timeout: OUTBOX, every: 500 });
  write(`it was sent ${one.method} ${one.path} with ${Object.keys(one.headers).filter((k) => /^(webhook-|content-type|user-agent)/.test(k)).sort().join(", ")}:`);
  write(`  ${one.body}`);
  check(signedWith(one, ok.secret), "it is not signed with the secret shown");
  check(!signedWith(one, others.flaky.secret) && !signedWith({ ...one, body: `${one.body} ` }, ok.secret), "another secret, or another body, is taken for signed too");
  check(Math.abs(Number(one.headers["webhook-timestamp"]) * 1000 - one.at) < 60_000, `its time is ${one.headers["webhook-timestamp"]}`);
  equal(JSON.parse(one.body).type, "deploy.succeeded", "its type");
  const delivered = await until("it to be said delivered", async () => (await deliveries(ok.id)).find((d) => d.status === "succeeded" && d.delivered_at), { timeout: 20_000 });
  write(`weft webhooks deliveries says: ${JSON.stringify({ event: delivered.event, status: delivered.status, tries: delivered.tries, code: delivered.last_status_code })}`);
  const again = await until("the one refused to be sent again", async () => told.to("/flaky").length > 1 && told.to("/flaky"), { timeout: 130_000, every: 1000 });
  equal(again[0].headers["webhook-id"] === again[1].headers["webhook-id"], true, "both tries have one id, by which a receiver knows them");
  check(again.every((r) => signedWith(r, others.flaky.secret)) && again[1].at - again[0].at > 55_000, `sent again after ${again[1].at - again[0].at} ms`);
  for (const [name, { id }] of Object.entries(others)) {
    const [d] = await until(`${name} to be tried`, async () => { const list = await deliveries(id); return list[0].tries >= (name === "flaky" ? 2 : 1) && list[0].status !== "delivering" && list; }, { timeout: 60_000, every: 1000 });
    write(`${name}: ${d.status}${d.last_error ? `, ${d.last_error}` : ""}`);
    equal(d.status, name === "flaky" ? "succeeded" : "failed", `what is said of ${name}`);
  }
  equal(told.to("/elsewhere").length, 0, "requests at where /moved sends them");
  await ann.weft(["webhooks", "deliveries", others.flaky.id], { code: 0 });
  for (const { id } of Object.values(others)) await ann.weft(["webhooks", "delete", id], { code: 0 });
}, { timeout: 260_000 });
await step("once its secret is changed, what is sent is signed with the new one and no more with the old", async () => {
  const now = shown((await ann.weft(["webhooks", "rotate", ok.id], { code: 0 })).out);
  const before = told.to("/ok").length;
  await ann.weft(["webhooks", "test", ok.id], { code: 0 });
  const one = await until("it to arrive", async () => told.to("/ok")[before], { timeout: OUTBOX, every: 500 });
  equal([signedWith(one, now), signedWith(one, ok.secret)], [true, false], "signed with the new secret, and with the old");
});
await step("a deploy that starts, one that succeeds and one that fails are each told of", async () => {
  machine = await server(ann, { name: "k", address: "127.0.0.11" });
  const work = await repo("hooked", { "index.html": "<h1>hooked</h1>\n" });
  await ann.weft("projects create hooked --repo acme/hooked", { code: 0 });
  const mine = { token: ann.token, as: "wh-ann" };
  const second = /whook_\w+/.exec((await ann.weft(["webhooks", "create", "--url", "https://hooks.walk.example/deploys", "--event", "deploy.started", "--event", "deploy.succeeded", "--event", "deploy.failed"], { code: 0 })).out)[0];
  const before = told.to("/ok").length;
  await deploy("hooked", [], mine);
  const real = await until("the deploy to be told of over HTTPS", async () => told.to("/ok")[before], { timeout: OUTBOX, every: 500 });
  write(`of a real deploy it was sent: ${real.body}`);
  equal(JSON.parse(real.body).type, "deploy.succeeded", "its type");
  await ann.weft(["webhooks", "delete", ok.id], { code: 0 });
  equal(events(await deliveries(second)), ["deploy.started", "deploy.succeeded"], "what it is told of a deploy that succeeds");
  put(work, { "package.json": { name: "hooked", scripts: { build: "exit 3" } } });
  await commit(work, "A build that fails");
  await push(work, "hooked");
  await deploy("hooked", [], { ...mine, status: "failed" });
  equal(events(await deliveries(second)), ["deploy.failed", "deploy.started", "deploy.succeeded"], "what it is told once one fails");
  await ann.weft(["webhooks", "delete", second], { code: 0 });
}, { timeout: 200_000 });
await step("a webhook 1,000 deliveries wait for says, in the CLI and on the tab, that an event was left out, and its deliveries say why", async () => {
  const url = "https://hooks.walk.example/full";
  const id = /whook_\w+/.exec((await ann.weft(["webhooks", "create", "--url", url, "--event", "deploy.failed"], { code: 0 })).out)[0];
  try {
    // As they are once its receiver was down for long, each due a day ahead, so that none is sent.
    const day = "(extract(epoch FROM now()) * 1000)::bigint + 86400000";
    const waiting = `INSERT INTO webhook_deliveries (endpoint_id, team, event, msg_id, payload, status, tries, due, last_status_code, last_error, created_at) SELECT id, team, 'deploy.failed', 'msg_walk_' || n, '{}', 'failed', 9, ${day}, 503, 'the webhook endpoint answered HTTP 503', ${day} - 86400000 FROM webhook_endpoints, generate_series(1, 1000) n WHERE id = '${id}'`;
    await quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", waiting], { code: 0 }));
    lacks((await ann.weft("webhooks", { code: 0 })).out, "left out", "the list, before");
    await deploy("hooked", [], { token: ann.token, as: "wh-ann", status: "failed" });
    await until("the webhook to say so", async () => (await quietly(() => ann.weft(["--json", "webhooks", "show", id], { code: 0 }))).json().left_out_at, { timeout: 20_000 });
    const list = (await ann.weft("webhooks", { code: 0 })).out;
    equal(list.split("\n").filter((line) => line.includes("An event was left out")).length, 1, "webhooks that say so");
    check(new RegExp(`An event was left out \\d+[sm] ago: 1,000 deliveries waited for this webhook already\\. Check that your receiver did not miss it\\.$`, "m").test(list), `the list says ${list}`);
    includes((await ann.weft(["webhooks", "deliveries", id], { code: 0, short: (text) => text.split("\n").slice(0, 2).join("\n") })).out, "\n  the webhook endpoint answered HTTP 503", "why they wait");
    const page = await person();
    await signIn(page, "wh-ann");
    await page.goto(`${new URL(page.url()).origin}/team/?tab=webhooks`);
    const row = page.getByRole("list", { name: "Webhooks" }).getByRole("listitem").filter({ hasText: url });
    await row.getByText(/^An event was left out .+: 1,000 deliveries waited for this webhook already\. Check that your receiver did not miss it\.$/).waitFor();
    equal(await page.getByText("An event was left out").count(), 1, "rows that say so");
    await settled(page);
    await shot(page, "webhooks-left-out-1280");
    await page.setViewportSize({ width: 375, height: 800 });
    await settled(page);
    equal(await sideways(page), 0, "pixels it scrolls sideways at 375");
    await shot(page, "webhooks-left-out-375");
    equal(page.met, [], "what went wrong in the browser");
    await page.context().close();
  } finally {
    await ann.weft(["webhooks", "delete", id], { code: 0 });
  }
}, { timeout: 240_000 });
await step("turned off it is told of nothing, and its address and events are changed with its secret kept", async () => {
  const before = (await deliveries(first)).length;
  await ann.weft(["webhooks", "update", first, "--enabled", "off"], { code: 0 });
  await deploy("hooked", [], { token: ann.token, as: "wh-ann", status: "failed" });
  equal((await deliveries(first)).length, before, "deliveries while it is off");
  never((await ann.weft(["webhooks", "update", first, "--enabled", "on", "--url", "https://hooks.walk.example/moved", "--event", "server.offline"], { code: 0 })).all, "what a change answers");
  await ann.weft(["webhooks", "update", first, "--url", "https://192.168.4.4/hook"], { code: 3 });
  await ann.weft(["webhooks", "show", first], { code: 0 });
});
await step("its secret is changed for another, shown once", async () => {
  const [old, now] = [secrets.at(-1), shown((await ann.weft(["webhooks", "rotate", first], { code: 0 })).out)];
  check(old !== now, "the secret it answers is the one before");
  never((await ann.weft("webhooks", { code: 0 })).all, "the list");
});
await step("someone of another team sees none of it and changes none of it, and an agent held to a project cannot name one", async () => {
  const bob = await newcomer("wh-bob");
  equal((await bob.weft("--json webhooks", { code: 0 })).json(), [], "bob's webhooks");
  for (const args of [["show"], ["deliveries"], ["test"], ["rotate"], ["update", "--enabled", "off"]]) {
    const [what, ...more] = args;
    await bob.weft(["webhooks", what, first, ...more], { code: 5 });
  }
  await bob.weft(["webhooks", "delete", first]);
  const kept = (await ann.weft("--json webhooks", { code: 0 })).json();
  equal(kept.map((h) => [h.id === first, h.enabled]), [[true, true]], "ann's webhook, after bob");
  const { token } = (await ann.weft("--json tokens create --name wh-agent --project hooked", { code: 0 })).json();
  for (const args of [["webhooks"], ["webhooks", "create", "--url", "https://hooks.walk.example/agent", "--event", "deploy.failed"], ["webhooks", "rotate", first]]) {
    const ran = await ann.weft(args, { token, as: "wh-agent" });
    check(ran.code === 4, `an agent held to one project: exit ${ran.code}, not 4`);
  }
});
await step("an agent signed in as its person does all of it over MCP", async () => {
  const agent = await agentWith(ann.token);
  try {
    const made = await agent.call("create_webhook", { url: INSIDE, events: "deploy.succeeded, server.offline" });
    equal(made.error, false, "create_webhook is an error");
    shown(made.text);
    const { id } = made.json();
    never((await agent.call("list_webhooks")).text, "list_webhooks");
    never((await agent.call("get_webhook", { id })).text, "get_webhook");
    equal((await agent.call("test_webhook", { id })).json().event, "deploy.succeeded", "the event a test sends");
    await until("it to be tried", async () => (await deliveries(id)).some((d) => d.tries > 0 && d.last_error), { timeout: OUTBOX, every: 1500 });
    includes((await agent.call("list_webhook_deliveries", { id })).text, "private");
    equal((await agent.call("update_webhook", { id, enabled: "off" })).json().enabled, false, "enabled");
    shown((await agent.call("rotate_webhook_secret", { id })).text);
    equal((await agent.call("delete_webhook", { id })).json().deleted, true, "deleted");
    equal((await agent.call("get_webhook", { id })).error, true, "get_webhook of one removed is an error");
    equal((await agent.call("create_webhook", { url: "https://127.0.0.1/hook", events: "deploy.failed" })).error, true, "create_webhook of an address inside is an error");
  } finally {
    agent.stop();
  }
});
await step("on the Team page one is added, its secret shown once, tested, turned off, rotated and removed", async () => {
  const url = "https://inside.walk.example:9443/from-the-page";
  const page = await person();
  await signIn(page, "wh-ann");
  const open = async () => { await page.goto(`${new URL(page.url()).origin}/team/?tab=webhooks`); await settled(page); };
  await open();
  await reveal(page, "Add an endpoint");
  const form = page.getByRole("form", { name: "Add a webhook" });
  await form.getByLabel("URL").fill(url);
  await form.getByRole("checkbox", { name: "deploy.failed" }).click();
  await form.getByRole("button", { name: "Add endpoint" }).click();
  const once = statusLines(page).filter({ hasText: "whsec_" });
  await once.waitFor();
  shown(await once.innerText());
  await settled(page);
  write(`(browser) it says: ${(await once.innerText()).replace(/\s+/g, " ")}`);
  await shot(page, "webhooks-secret-shown-once");
  const row = page.getByRole("list", { name: "Webhooks" }).getByRole("listitem").filter({ hasText: url }).first();
  await page.getByRole("button", { name: `Test ${url}` }).click();
  await row.getByText("Queued a").waitFor();
  await row.getByRole("list", { name: "Deliveries" }).waitFor();
  await page.getByRole("button", { name: `Turn off ${url}` }).click();
  await page.getByRole("button", { name: `Turn on ${url}` }).waitFor();
  await open();
  never(await words(page), "the page, read again");
  await page.getByRole("button", { name: `Show deliveries for ${url}` }).click();
  await row.getByRole("list", { name: "Deliveries" }).waitFor();
  await settled(page);
  await shot(page, "webhooks-1280");
  await page.setViewportSize({ width: 375, height: 800 });
  await settled(page);
  equal(await sideways(page), 0, "pixels it scrolls sideways at 375");
  await shot(page, "webhooks-375");
  await page.setViewportSize({ width: 1280, height: 900 });
  await removing(page, "Rotate", url, "Rotate secret");
  await once.waitFor();
  shown(await once.innerText());
  await removing(page, "Remove", url, "Remove endpoint");
  await page.getByText(`Removed ${url}.`).waitFor();
  equal((await ann.weft("--json webhooks", { code: 0 })).json().map((h) => h.id), [first], "webhooks left");
  equal(page.met, [], "what went wrong in the browser");
  await page.context().close();
}, { timeout: 120_000 });
await step("a server that goes offline is told of", async () => {
  const before = (await deliveries(first)).length;
  await machine.die();
  const told = await until("server.offline to be queued", async () => { const list = await deliveries(first); return list.length > before && list; }, { timeout: 200_000, every: 3000 });
  equal(told[0].event, "server.offline", "the newest delivery");
}, { timeout: 220_000 });
await step("removed, it is gone, and there is none to remove again", async () => {
  await ann.weft(["webhooks", "delete", first], { code: 0 });
  await ann.weft(["webhooks", "delete", first], { code: 5 });
  await ann.weft(["webhooks", "deliveries", first], { code: 5 });
  await ann.weft("webhooks", { code: 0 });
});
await close();
await machine?.die();
told?.stop();
done();
