// The hosted plan, held to however much is asked at once: one app and two servers with no card, one link to pay at, a
// plan that ends and is paid for again, and what a referral earns. A control plane of its own (:4791, data in memory)
// with two real agents, beside Stripe's stand-in (tools/e2e/stripe.mjs, :4792): never Stripe itself.
// Covers: crates/*/src/{billing,billing_events,referrals,stripe_events,allowances}
// Covers: crates/application/src/{stripe_endpoint,free_gate} crates/contracts/src/{catalog_billing,catalog_referrals}
// Covers: crates/domain/src/{discount,referral,allowance}
// Covers: crates/adapters/*/src/{billing,referrals,stripe_events,allowances} crates/adapters/stripe
// Covers: bins/control-plane/src/{billing,referral_pass,stripe_endpoint,stripe_events,stripe_settings,plan_moved}
// Covers: bins/control-plane/src/http/{billing,referrals} bins/cli/src/{billing,referrals}
// Covers: web/dashboard/src/{plan,referrals,account-size} web/sdk/src/{billing-types,referral-types}
// Covers: tools/e2e/{stripe,stripe-invoices.mjs}
import crypto from "node:crypto";
import { PROMOS } from "../../e2e/stripe-invoices.mjs";
import { api, area, ask, check, done, equal, includes, quietly, repo, step, TREE, until, write } from "../lib.mjs";
import { beside, database, ownControl } from "../own-control.mjs";
import { installKey, Person, Server } from "../team.mjs";

area("billing", "The hosted plan, however much is asked at once");
const [STRIPE, secret] = ["http://127.0.0.1:4792", `whsec_${crypto.randomBytes(16).toString("hex")}`];
const { at: AT, token, start, op } = ownControl(4791);
beside("stripe-billing", "node", [`${TREE}/tools/e2e/stripe.mjs`, "4792", `${AT}/v1/webhooks/stripe`], { STRIPE_WEBHOOK_SECRET: secret });
await until("Stripe's stand-in", async () => (await ask(`${STRIPE}/`)).status > 0, { timeout: 10_000, every: 100 });
const BILLS = {
  WEFT_OPEN_SIGN_UP: "1", WEFT_STRIPE_SECRET_KEY: "sk_test_stand_in", WEFT_STRIPE_WEBHOOK_SECRET: secret, WEFT_STRIPE_PRICE: "price_weft_plan", WEFT_STRIPE_API: STRIPE,
};
let stop = await start("billing", BILLS);
const APPS = ["bl-one", "bl-two", "bl-three"];
const CARD = "Add a card to keep deploying";
const deployments = async (app) => { const got = (await quietly(() => op(["--json", "deployments", "list", app], { code: 0 }))).json(); return got.deployments ?? got; };
const newest = (app) => until(`${app}'s newest deployment to end`, async () => { const [one] = await deployments(app); return one && one.status !== "building" && one; }, { timeout: 120_000 });
/** Which of the three goes first is a race: what each became is written down without its name. */
const unnamed = (text) => String(text).replace(/bl-(one|two|three)/g, "<app>").trim();
const plan = (words) => until(`the plan to say "${words}"`, async () => (await op("billing", { code: 0 })).out.includes(words), { timeout: 45_000 });
/** The code Stripe's stand-in has for the promotion `id`: written there alone. */
const codeOf = (id) => PROMOS.find((promo) => promo.id === id).code;
/** A link to pay at, as the Plan tab asks for one with a code typed in. */
const checkout = (code) => api("POST", "/v1/billing/checkout", { base: AT, token, body: code ? { promo_code: code } : {} });
const pay = async (url) => (await quietly(() => ask(url, { method: "POST" }))).status;
/** Starts the agent of the server `id`, the `n`th here, with the key its install script holds. */
const runs = async (id, n) => {
  const { key } = await quietly(() => installKey({ weft: op }, id));
  agents.push(await new Server({ id, key, name: `bl${n}`, address: `127.0.0.${27 + n}`, env: { WEFT_CONTROL_PLANE: AT } }).starts());
};
let [ids, agents, free, waits] = [[], [], APPS[0], APPS.slice(1)];

await step("six servers added at once with no card: two are kept, and four are told that a third needs the plan", async () => {
  const tried = await quietly(() => Promise.all([1, 2, 3, 4, 5, 6].map((n) => op(["--json", "servers", "connect", `203.0.113.${n}`, "--user", "deploy"]))));
  equal(tried.map((t) => t.code).sort(), [0, 0, 8, 8, 8, 8], "how the six ended");
  for (const said of new Set(tried.filter((t) => t.code === 8).map((t) => t.err.trim()))) write(`refused: ${said}`);
  ids = tried.filter((t) => t.code === 0).map((t) => t.json().id ?? t.json().server.id);
});
await step("three projects deployed before any is live, on two servers: one goes live, and the others end for want of a card", async () => {
  check(ids.length >= 2, "there are no two servers to build on");
  await repo("bl-app", { "vercel.json": { buildCommand: "sleep 3", outputDirectory: "public" }, "public/index.html": "<h1>one</h1>" });
  for (const app of APPS) await op(["projects", "create", app, "--repo", "acme/bl-app"], { code: 0 });
  for (const app of APPS) await quietly(() => op(["deploy", app], { code: 0 }));
  for (const [i, id] of ids.slice(0, 2).entries()) await runs(id, i);
  const became = await Promise.all(APPS.map(async (app) => [app, await newest(app)]));
  // Set whatever became of them, so that the steps after say something of their own.
  free = became.find(([, one]) => one.status === "ready")?.[0] ?? APPS[0];
  waits = APPS.filter((app) => app !== free);
  equal(became.map(([, one]) => one.status).sort(), ["failed", "failed", "ready"], "what the three became");
  for (const said of new Set(became.filter(([app]) => app !== free).map(([, one]) => unnamed(one.error ?? one.reason ?? JSON.stringify(one))))) { includes(said, CARD); write(`the others: ${said}`); }
  await op("billing", { code: 0 });
}, { timeout: 300_000 });
await step("with one app live every new deploy waits for a card; with that app deleted, another takes its place", async () => {
  const [next] = waits;
  for (const app of [next, free]) {
    const refused = await quietly(() => op(["deploy", app]));
    equal(refused.code, 8, `a deploy of ${app === free ? "the app that is live" : "another app"}`);
    includes(refused.err, CARD);
  }
  await quietly(() => op(["projects", "delete", free], { code: 0 }));
  await quietly(() => op(["deploy", next], { code: 0 }));
  equal((await newest(next)).status, "ready", "the next one's deployment, once the first is gone");
  [free, waits] = [next, waits.slice(1)];
  write("one app at a time is free, whichever it is");
}, { timeout: 300_000 });
let link;
await step("the link to pay at stays while a code is mistyped; one with a code takes its place, and the old one cannot be paid", async () => {
  const [first, again] = [(await checkout()).json().url, (await checkout()).json().url];
  equal(again, first, "the link asked for twice");
  const mistyped = await checkout("NOSUCH");
  equal(mistyped.status, 400, "a code Stripe has not");
  equal((await checkout()).json().url, first, "the link after a mistyped code");
  link = (await checkout(codeOf("promo_early25"))).json().url;
  check(link && link !== first, `the link with a code is ${link}`);
  equal([await pay(first), await pay(link)], [404, 303], "paying at the first link and at the one with the code");
  await plan("(80% off forever)");
  await op("billing", { code: 0 });
  equal((await op("billing checkout")).code, 6, "asking to pay twice");
});
await step("while Stripe does not accept the control plane's settings, a checkout and the portal say whom to turn to", async () => {
  const may = (what) => quietly(() => ask(`${STRIPE}/_stand-in/webhook_endpoints/key`, { method: "POST", body: JSON.stringify({ may: what }) }));
  const late = new Person("bl-late");
  await quietly(() => late.through(`${AT}/v1/auth/github?next=%2F`));
  const words = "Stripe refused: this control plane's Stripe settings need a look from whoever runs it";
  await may("nothing");
  try {
    for (const body of [{}, { promo_code: "EARLY25" }]) {
      const refused = await late.open(`${AT}/v1/billing/checkout`, { method: "POST", follow: false, body: JSON.stringify(body), headers: { "content-type": "application/json" } });
      equal([refused.status, refused.json()], [400, { code: "invalid_input", message: words }], "a checkout");
    }
    const portal = await op("billing portal");
    check(portal.code !== 0, "the portal opened");
    includes(portal.all, words, "the portal");
  } finally {
    await may("write");
  }
  await op("billing portal", { code: 0 });
});
await step("on the plan, another app goes live and a third server is added", async () => {
  await quietly(() => op(["deploy", waits[0]], { code: 0 }));
  equal((await newest(waits[0])).status, "ready", "a second app's deployment");
  // It counts once its agent has called in, and is paid for at the next look, every half minute.
  const id = (await op("--json servers connect 203.0.113.7 --user deploy", { code: 0 })).json().id;
  await runs(id, 2);
  await plan("on: 3 servers");
}, { timeout: 250_000 });
await step("the plan ended at Stripe: what is live stays, deploys and servers wait for a card, and paid again it is all on", async () => {
  const [sub] = (await quietly(() => ask(`${STRIPE}/_stand-in/subscriptions`))).json();
  await quietly(() => ask(`${STRIPE}/_stand-in/subscriptions/${sub.id}`, { method: "POST", body: "status=canceled", headers: { "content-type": "application/x-www-form-urlencoded" } }));
  await plan("lapsed");
  await op("billing", { code: 0 });
  equal([(await quietly(() => op(["deploy", waits[0]]))).code, (await op("servers connect 203.0.113.8 --user deploy")).code], [8, 8], "a deploy and a server with the plan ended");
  equal((await quietly(() => Promise.all([free, waits[0]].map(deployments)))).map((list) => list.find((d) => d.production)?.status !== "failed"), [true, true], "both apps still in production");
  const anew = (await checkout()).json().url;
  equal(await pay(anew), 303, "paying again");
  await plan("on: 3 servers");
  await quietly(() => op(["deploy", waits[0]], { code: 0 }));
  equal((await newest(waits[0])).status, "ready", "a deploy once it is paid again");
}, { timeout: 200_000 });
const signs = async (login, code) => { const one = new Person(login); await quietly(() => one.through(`${AT}/v1/auth/github?next=%2F${code ? `&ref=${code}` : ""}`)); return one; };
const call = (who, method, at, body) => who.open(`${AT}${at}`, { method, follow: false, ...(body === undefined ? {} : { body: JSON.stringify(body), headers: { "content-type": "application/json" } }) });
let ref;
const earned = async () => (await quietly(() => call(ref, "GET", "/v1/referrals"))).json();
const friendPays = async (login, code, promo, wanted) => {
  const friend = await signs(login, code);
  const at = (await quietly(() => call(friend, "POST", "/v1/billing/checkout", promo ? { promo_code: promo } : {}))).json().url;
  equal(await pay(at), 303, `${login} paying`);
  if (wanted) await until(`what ${login} is worth`, async () => { const { signed_up, converted, earned_cents } = await earned(); return JSON.stringify([signed_up, converted, earned_cents]) === JSON.stringify(wanted); }, { timeout: 20_000 });
  return friend;
};
await step("a referral earns what the friend paid: nothing for a plan that is free, and five dollars for one of five", async () => {
  ref = await signs("bl-ref");
  const { code } = await earned();
  check(code, "no code to give a friend");
  for (const [login, promo, wanted] of [["bl-free", codeOf("promo_forever_100"), [1, 0, 0]], ["bl-paid", undefined, [2, 1, 500]]]) {
    await friendPays(login, code, promo, wanted);
    write(`${login}, ${promo ? "on a plan that is free" : "who paid $5.00"}: signed up ${wanted[0]}, paid ${wanted[1]}, earned ${wanted[2]} cents`);
  }
});
await step("a credit Stripe has under a key it forgot, and Weft did not mark, is marked and not made again", async () => {
  equal(await pay((await quietly(() => call(ref, "POST", "/v1/billing/checkout", {}))).json().url), 303, "the referrer paying");
  const { customer } = (await quietly(() => ask(`${STRIPE}/_stand-in/subscriptions`))).json().at(-1);
  const balance = (method, body) => quietly(() => ask(`${STRIPE}/v1/customers/${customer}/balance_transactions`, { method, body, headers: { authorization: "Bearer sk_test_stand_in", "stripe-version": "2025-03-31.basil", "content-type": "application/x-www-form-urlencoded" } }));
  equal((await balance("POST", "amount=-500&currency=usd&description=Weft+referral%3A+bl-owed+signed+up")).status, 200, "the credit made before");
  await friendPays("bl-owed", (await earned()).code, undefined, [3, 2, 1000]);
  const made = (await balance("GET")).json().data.map((one) => one.description).sort();
  equal(made, ["Weft referral: bl-owed signed up", "Weft referral: bl-paid signed up"], "the referrer's credits at Stripe");
  write("the friend's payment was marked with the credit that was there: two friends paid, two credits");
});
for (const agent of agents) await agent.stop();
await stop();
await step("a friend pays and Stripe's word of the invoice never comes: started again, the control plane asks, and the credit is there", async () => {
  // Each referral is asked about once a day, which the database keeps: what the next one is to find has to outlive it.
  const kept = await database("weft_walk_billing");
  const invoices = async (sent) => equal((await quietly(() => ask(`${STRIPE}/_stand-in/events`, { method: "POST", body: JSON.stringify({ type: "invoice.paid", sent }) }))).status, 200, "Stripe told what to send");
  try {
    stop = await start("billing-kept", { ...BILLS, WEFT_DATABASE_URL: kept.url });
    ref = await signs("bl-asker");
    await invoices(false);
    const friend = await friendPays("bl-unheard", (await earned()).code);
    // Stopped before it has seen to the payment's other events, it knows no customer to ask about, and asks a day later.
    await until("the friend's plan to be on", async () => (await call(friend, "GET", "/v1/billing")).json().standing === "active", { timeout: 20_000 });
    await stop();
    // It may have asked about the friend before they paid: that was a day ago now.
    await kept.psql("UPDATE referrals SET taken_at = taken_at - 86400000");
    stop = await start("billing-again", { ...BILLS, WEFT_DATABASE_URL: kept.url });
    const credited = async () => { const { converted, earned_cents } = await earned(); return converted === 1 && earned_cents === 500; };
    await until("the credit nobody told of", credited, { timeout: 60_000 });
    write("one friend paid $5.00, no word of it came, and the credit was there within a minute");
  } finally {
    await stop();
    await invoices(true);
    await kept.gone();
  }
}, { timeout: 150_000 });
await step("a plan that ended is saved as lapsed only once the activity log can say so, and is told once", async () => {
  const kept = await database("weft_walk_untold");
  try {
    stop = await start("billing-untold", { ...BILLS, WEFT_DATABASE_URL: kept.url });
    const payer = await friendPays("bl-untold");
    const standing = () => kept.psql("SELECT standing FROM billing WHERE subscription IS NOT NULL");
    // Asked of the database: the page would read the plan from Stripe itself, and save it.
    await until("the plan to be on", async () => (await standing()) === "active", { timeout: 20_000 });
    const lapsed = async () => (await quietly(() => call(payer, "GET", "/v1/activity"))).json().filter(({ what }) => what.startsWith("plan lapsed")).length;
    await kept.psql("CREATE SEQUENCE walk_unlapsed; CREATE FUNCTION walk_unlapsed() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('walk_unlapsed'); RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_unlapsed BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.what LIKE 'plan lapsed%') EXECUTE FUNCTION walk_unlapsed()");
    const { id } = (await quietly(() => ask(`${STRIPE}/_stand-in/subscriptions`))).json().at(-1);
    await quietly(() => ask(`${STRIPE}/_stand-in/subscriptions/${id}`, { method: "POST", body: "status=canceled", headers: { "content-type": "application/x-www-form-urlencoded" } }));
    await until("the log to refuse the entry", async () => (await kept.psql("SELECT is_called FROM walk_unlapsed")) === "t", { timeout: 20_000 });
    equal([await standing(), await lapsed()], ["active", 0], "the plan with nothing said of it, and how often it was said");
    await kept.psql("DROP TRIGGER walk_unlapsed ON activity");
    await until("the plan to lapse", async () => (await standing()) === "lapsed", { timeout: 60_000 });
    equal(await lapsed(), 1, "how often the log says it");
    write("the entry was refused and the plan stayed on; with the log back, Stripe's event was handled again: lapsed, and told once");
  } finally {
    await stop();
    await kept.gone();
  }
}, { timeout: 120_000 });
done();
