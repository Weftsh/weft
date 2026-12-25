#!/usr/bin/env node
// A Stripe stand-in for the dashboard's browser tests and the flows in docs/e2e.md (decision 0087): the calls Weft
// makes to Stripe's API (read a price, make and read a checkout session, read a subscription, set its quantity,
// cancel it, open a portal session, make a customer, credit its balance, list its balance's transactions, list its
// invoices, list the webhook endpoints, set the events of one), answered in Stripe's shapes, with any key that starts `sk_test_` but not
// `sk_test_bad` and only the API version Weft pins. Its checkout page is a page a person pays at with one button; its
// portal page cancels the plan or makes the card fail. Each change to a subscription is sent to Weft's webhook as
// Stripe sends it, signed with the webhook secret the stand-in is given in STRIPE_WEBHOOK_SECRET (never on its
// command line), and a quantity change is recorded as Stripe's prorations would be. The operator's price is
// `price_weft_plan`, the plan's graduated tiers. Never for production: point a control plane at it with
//   WEFT_STRIPE_API=http://127.0.0.1:4704 WEFT_STRIPE_PRICE=price_weft_plan
// Usage: STRIPE_WEBHOOK_SECRET=whsec_... node tools/e2e/stripe.mjs [port] [webhook url]
//   STRIPE_EVENTS_AFTER_MS=3000 sends a paid checkout's events that long after the person is sent back, as real
//   Stripe's may arrive, so a test sees what the dashboard shows before Stripe's word does.
//   (4704 and http://127.0.0.1:4700/v1/webhooks/stripe by default; port 0 picks one and prints it)
// Tests move it as Stripe would: POST /_stand-in/subscriptions/<id> with status=past_due (or unpaid, canceled, ...),
// POST /_stand-in/sessions/<id>/expire, and GET /_stand-in/subscriptions/<id> for its prorations. It has one webhook
// endpoint, enabled, at the webhook url, that sends every event; a test has others in its place, or a key that may do
// less with them:
//   POST /_stand-in/webhook_endpoints  [{"url": "https://...", "status": "disabled", "enabled_events": ["invoice.paid"]}]
//   POST /_stand-in/webhook_endpoints/key  {"may": "read"}   (or "write", as it starts, which reads too, or "none"; with
//   "nothing" it may make no call at all, of any kind)
// What it sends does not follow them: every event goes to the webhook url, but those of a kind it was told not to send.
// They are lost; once told to send that kind again, it sends those that come after:
//   POST /_stand-in/events  {"type": "invoice.paid", "sent": false}   (or true)

import crypto from "node:crypto";
import http from "node:http";

import { PRICE, PROMOS, invoices, monthly, paidInvoice } from "./stripe-invoices.mjs";

const VERSION = "2025-03-31.basil";
const SECRET = process.env.STRIPE_WEBHOOK_SECRET ?? "";
const EVENTS_AFTER_MS = Number(process.env.STRIPE_EVENTS_AFTER_MS ?? 0);
const WEBHOOK = process.argv[3] ?? "http://127.0.0.1:4700/v1/webhooks/stripe";
const MONTH = 30 * 24 * 3600;

const sessions = new Map();
const subscriptions = new Map();
const prorations = new Map();
const customers = new Set();
/** The balance transaction made under each Idempotency-Key (decision 0198). */
const balanceCredits = new Map();
/** Every balance transaction, newest first. */
const transactions = [];
/** The customer made under each Idempotency-Key. */
const customersMade = new Map();
/** Counted from when it started: a database that outlives it holds the ids it gave before, and an event's only once. */
let next = Date.now();
/** What the key may do with webhook endpoints: `write`, which reads too, `read` or `none`; `nothing` is no call at all. */
let endpointsKey = "write";
/** The kinds of event it sends none of. */
const unsent = new Set();
const NOT_ALLOWED = "The provided key 'sk_test_********' does not have the required permissions for this endpoint.";
let base = "";
const id = (kind) => `${kind}_test_${next++}`;
const endpoint = ({ url, status = "enabled", enabled_events = ["*"] }) =>
  ({ id: id("we"), object: "webhook_endpoint", api_version: null, livemode: false, url, status, enabled_events });
let endpoints = [endpoint({ url: WEBHOOK })];
const now = () => Math.floor(Date.now() / 1000);

const send = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};
const refuse = (res, status, message, code, param) =>
  send(res, status, { error: { type: "invalid_request_error", code, message, param } });
const missing = (res, what) => refuse(res, 404, `No such ${what}`, "resource_missing");
/** The customer a form names is not there: a 400, as for every parameter that is wrong. */
const noCustomer = (res, customer) => refuse(res, 400, `No such customer: '${customer}'`, "resource_missing", "customer");
const page = (res, title, body) => {
  res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
  res.end(`<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width">` +
    `<title>${title}</title><body style="font:16px system-ui;max-width:28rem;margin:3rem auto;padding:0 1rem">` +
    `<p style="color:#635bff;font-weight:600">Stripe stand-in</p>${body}</body>`);
};
const escape = (s) => String(s).replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
const redirect = (res, to) => {
  res.writeHead(303, { location: to });
  res.end();
};

const readText = (req) =>
  new Promise((resolve) => {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => resolve(body));
  });
const readBody = async (req) => new URLSearchParams(await readText(req));

/** An event sent to Weft's webhook as Stripe sends it: a JSON body and a `Stripe-Signature` over `t.body`. */
async function deliver(type, object) {
  if (unsent.has(type)) return console.log(`${type} ${object.id} → not sent, as told`);
  const body = JSON.stringify({ id: id("evt"), object: "event", type, api_version: VERSION, data: { object } });
  const t = now();
  const v1 = crypto.createHmac("sha256", SECRET).update(`${t}.${body}`).digest("hex");
  for (let attempt = 1; attempt <= 3; attempt++) {
    try {
      const answer = await fetch(WEBHOOK, {
        method: "POST",
        headers: { "content-type": "application/json", "stripe-signature": `t=${t},v1=${v1}` },
        body,
      });
      console.log(`${type} ${object.id} → ${answer.status}`);
      if (answer.ok) return;
    } catch (error) {
      console.log(`${type} ${object.id} → ${error.message}`);
    }
    await new Promise((r) => setTimeout(r, 1000 * attempt));
  }
}

/** A person pays at an open session: Stripe completes it and makes its subscription. */
async function pay(session) {
  const customer = session.customer ?? id("cus");
  customers.add(customer);
  const subscription = {
    id: id("sub"), object: "subscription", customer, status: "active", cancel_at_period_end: false,
    metadata: { weft_team: session.x_team },
    items: { data: [{ id: id("si"), quantity: session.x_quantity, price: { id: PRICE.id }, current_period_end: now() + MONTH, discounts: [] }] },
    discount: null,
    discounts: session.x_promo
      ? [{ id: id("di"), object: "discount", coupon: { amount_off: null, currency: null, duration_in_months: null, ...session.x_promo.coupon },
          promotion_code: session.x_promo.id, end: null, subscription: null }]
      : [],
  };
  subscriptions.set(subscription.id, subscription);
  prorations.set(subscription.id, []);
  Object.assign(session, { status: "complete", url: null, subscription: subscription.id, customer });
  const invoice = paidInvoice(id("in"), now(), subscription, session.x_promo);
  // Stripe promises no order: the invoice first is the one that names a customer nobody has stored yet.
  const events = async () => {
    await deliver("invoice.paid", invoice);
    await deliver("customer.subscription.created", subscription);
    await deliver("checkout.session.completed", session);
  };
  if (EVENTS_AFTER_MS > 0) setTimeout(events, EVENTS_AFTER_MS);
  else await events();
}

async function setStatus(subscription, status) {
  subscription.status = status;
  await deliver(status === "canceled" ? "customer.subscription.deleted" : "customer.subscription.updated", subscription);
}

/** A subscription as Stripe answers it: `discounts` expanded into objects only when `expand[]=discounts` asks. */
const answered = (subscription, url) => url.searchParams.getAll("expand[]").includes("discounts")
  ? subscription
  : { ...subscription, discounts: subscription.discounts.map((d) => d.id) };

/** A page of `all`, as Stripe lists: `limit` of them after the one `starting_after` names, and whether more follow. */
function list(res, asked, path, all, what) {
  const after = asked.get("starting_after");
  const from = after ? all.findIndex((one) => one.id === after) + 1 : 0;
  if (after && from === 0) return refuse(res, 400, `No such ${what}: '${after}'`, "resource_missing", "starting_after");
  const until = from + Number(asked.get("limit") ?? 10);
  return send(res, 200, { object: "list", url: path, data: all.slice(from, until), has_more: until < all.length });
}

/** The account's webhook endpoints: a page of them, newest last, or the events of one set to the whole list given. */
function webhookEndpoints(req, res, asked, one) {
  const reads = req.method === "GET";
  if (endpointsKey === "none" || (!reads && endpointsKey !== "write")) return refuse(res, 403, NOT_ALLOWED);
  if (reads) return list(res, asked, "/v1/webhook_endpoints", endpoints, "webhook endpoint");
  const found = endpoints.find((e) => e.id === one);
  if (!found) return missing(res, `webhook endpoint: '${one}'`);
  const events = [...asked].filter(([field]) => /^enabled_events\[\d*\]$/.test(field)).map(([, event]) => event);
  if (events.length > 0) found.enabled_events = events;
  return send(res, 200, found);
}

const shownSession = ({ x_quantity, x_team, x_promo, ...session }) => session;

async function api(req, res, url) {
  const key = (req.headers.authorization ?? "").replace(/^Bearer /, "");
  if (!key.startsWith("sk_test_") || key.startsWith("sk_test_bad")) return refuse(res, 401, "Invalid API Key provided");
  if (endpointsKey === "nothing") return refuse(res, 403, NOT_ALLOWED);
  if (req.headers["stripe-version"] !== VERSION) return refuse(res, 400, `This stand-in answers ${VERSION} only`);
  const asked = req.method === "POST" ? await readBody(req) : url.searchParams;
  const path = url.pathname;
  if (req.method === "GET" && path.startsWith("/v1/prices/")) {
    return path === `/v1/prices/${PRICE.id}` ? send(res, 200, PRICE) : missing(res, `price: '${path.slice(11)}'`);
  }
  if (req.method === "GET" && path === "/v1/promotion_codes") {
    const code = (asked.get("code") ?? "").toUpperCase();
    const activeOnly = asked.get("active") === "true";
    const data = PROMOS.filter((p) => p.code.toUpperCase() === code && (!activeOnly || p.active));
    return send(res, 200, { object: "list", data });
  }
  if (req.method === "POST" && path === "/v1/checkout/sessions") {
    if (asked.get("allow_promotion_codes") && asked.get("discounts[0][promotion_code]")) {
      return refuse(res, 400, "You may only specify one of these parameters: allow_promotion_codes, discounts");
    }
    if (asked.get("mode") !== "subscription") return refuse(res, 400, "mode must be subscription");
    if (asked.get("line_items[0][price]") !== PRICE.id) return missing(res, `price: '${asked.get("line_items[0][price]")}'`);
    const customer = asked.get("customer");
    if (customer && !customers.has(customer)) return noCustomer(res, customer);
    const sid = id("cs");
    const session = {
      id: sid, object: "checkout.session", status: "open", mode: "subscription", url: `${base}/c/pay/${sid}`,
      client_reference_id: asked.get("client_reference_id"), customer: customer ?? null, subscription: null,
      success_url: asked.get("success_url"), cancel_url: asked.get("cancel_url"),
      x_quantity: Number(asked.get("line_items[0][quantity]") ?? 1),
      x_team: asked.get("subscription_data[metadata][weft_team]"),
      x_payment_method_collection: asked.get("payment_method_collection") ?? "always",
      x_promo: PROMOS.find((p) => p.id === asked.get("discounts[0][promotion_code]")) ?? null,
    };
    sessions.set(sid, session);
    return send(res, 200, shownSession(session));
  }
  const one = path.match(/^\/v1\/checkout\/sessions\/(\w+)$/);
  if (req.method === "GET" && one) {
    const session = sessions.get(one[1]);
    return session ? send(res, 200, shownSession(session)) : missing(res, `checkout.session: '${one[1]}'`);
  }
  const over = path.match(/^\/v1\/checkout\/sessions\/(\w+)\/expire$/);
  if (req.method === "POST" && over) {
    const session = sessions.get(over[1]);
    if (!session) return missing(res, `checkout.session: '${over[1]}'`);
    if (session.status !== "open") {
      return refuse(res, 400, 'Only Checkout Sessions with a status in ["open"] can be expired.');
    }
    Object.assign(session, { status: "expired", url: null });
    return send(res, 200, shownSession(session));
  }
  const sub = path.match(/^\/v1\/subscriptions\/(\w+)$/);
  const found = sub && subscriptions.get(sub[1]);
  if (sub && !found) return missing(res, `subscription: '${sub[1]}'`);
  if (req.method === "GET" && sub) return send(res, 200, answered(found, url));
  if (req.method === "POST" && sub) {
    if (found.status === "canceled") {
      return refuse(res, 400, "A canceled subscription can only update its cancellation_details and metadata.");
    }
    const item = found.items.data[0];
    if (asked.get("items[0][id]") !== item.id) return refuse(res, 400, `No such subscription item: '${asked.get("items[0][id]")}'`);
    const quantity = Number(asked.get("items[0][quantity]"));
    if (!Number.isInteger(quantity) || quantity < 1) return refuse(res, 400, "Invalid integer");
    if (asked.get("proration_behavior") === "create_prorations" && quantity !== item.quantity) {
      const left = Math.max(0, item.current_period_end - now()) / MONTH;
      const cents = Math.round((monthly(quantity) - monthly(item.quantity)) * left);
      prorations.get(found.id).push({ from: item.quantity, to: quantity, cents, at: now() });
    }
    item.quantity = quantity;
    // Stripe answers the call, then sends its events: a caller holding a lock while it asks is never kept waiting
    // on its own webhook.
    send(res, 200, found);
    return deliver("customer.subscription.updated", found);
  }
  if (req.method === "DELETE" && sub) {
    found.status = "canceled";
    send(res, 200, found);
    return deliver("customer.subscription.deleted", found);
  }
  if (req.method === "POST" && path === "/v1/billing_portal/sessions") {
    const customer = asked.get("customer");
    if (!customers.has(customer)) return noCustomer(res, customer);
    const pid = id("bps");
    sessions.set(pid, { id: pid, portal: customer, return_url: asked.get("return_url") });
    return send(res, 200, { id: pid, object: "billing_portal.session", url: `${base}/p/session/${pid}` });
  }
  if (req.method === "POST" && path === "/v1/customers") {
    const key = req.headers["idempotency-key"] ?? "";
    const cid = customersMade.get(key) ?? id("cus");
    if (key) customersMade.set(key, cid);
    customers.add(cid);
    return send(res, 200, {
      id: cid, object: "customer",
      metadata: { weft_team: asked.get("metadata[weft_team]") ?? null },
    });
  }
  const balance = path.match(/^\/v1\/customers\/(\w+)\/balance_transactions$/);
  if (balance && !customers.has(balance[1])) return missing(res, `customer: '${balance[1]}'`);
  if (req.method === "GET" && balance) {
    return list(res, asked, path, transactions.filter((t) => t.customer === balance[1]), "customer balance transaction");
  }
  if (req.method === "POST" && balance) {
    const key = req.headers["idempotency-key"] ?? "";
    if (key && balanceCredits.has(key)) return send(res, 200, balanceCredits.get(key));
    const made = {
      id: id("cbt"), object: "customer_balance_transaction", customer: balance[1],
      amount: Number(asked.get("amount") ?? 0), currency: asked.get("currency") ?? "usd",
      description: asked.get("description") ?? null,
    };
    transactions.unshift(made);
    if (key) balanceCredits.set(key, made);
    return send(res, 200, made);
  }
  if (req.method === "GET" && path === "/v1/invoices") {
    const [customer, status] = [asked.get("customer"), asked.get("status")];
    if (customer && !customers.has(customer)) return noCustomer(res, customer);
    const wanted = invoices.filter((i) => (!customer || i.customer === customer) && (!status || i.status === status));
    return list(res, asked, path, wanted, "invoice");
  }
  const hook = path.match(/^\/v1\/webhook_endpoints(?:\/(\w+))?$/);
  if (hook && req.method === (hook[1] ? "POST" : "GET")) return webhookEndpoints(req, res, asked, hook[1]);
  return refuse(res, 404, `Unrecognized request URL (${req.method}: ${path})`);
}

async function pages(req, res, url) {
  const checkout = url.pathname.match(/^\/c\/pay\/(\w+)$/);
  const session = checkout && sessions.get(checkout[1]);
  if (session && req.method === "GET") {
    if (session.status !== "open") return page(res, "Checkout", `<p>This checkout session is no longer open.</p>`);
    const dollars = (monthly(session.x_quantity) / 100).toFixed(2);
    const cardLine = session.x_payment_method_collection === "if_required"
      ? "no card required ($0 forever)."
      : "card 4242 4242 4242 4242.";
    return page(res, "Pay Weft", `<h1>Weft plan</h1><p>${dollars} a month for ${session.x_quantity} ` +
      `server${session.x_quantity === 1 ? "" : "s"}, ${cardLine}</p>` +
      `<form method="post"><button>Pay</button></form><p><a href="${escape(session.cancel_url)}">Back to Weft</a></p>`);
  }
  if (session && req.method === "POST" && session.status === "open") {
    await pay(session);
    return redirect(res, session.success_url.replace("{CHECKOUT_SESSION_ID}", session.id));
  }
  const portal = url.pathname.match(/^\/p\/session\/(\w+)(\/cancel|\/fail|\/discount)?$/);
  const opened = portal && sessions.get(portal[1]);
  if (opened?.portal) {
    const theirs = [...subscriptions.values()].filter((s) => s.customer === opened.portal && s.status !== "canceled");
    if (req.method === "POST" && portal[2] === "/discount") {
      // A coupon applied or removed in Stripe's portal: kept on the subscription, and no event sent, so Weft
      // learns of it only by reading the subscription.
      const code = ((await readBody(req)).get("code") ?? "").trim().toUpperCase();
      const promo = PROMOS.find((p) => p.code === code);
      if (code && !promo) return page(res, "Billing", `<p>Promotion code not found or inactive</p>`);
      for (const s of theirs) {
        s.discounts = promo ? [{ id: id("di"), object: "discount",
          coupon: { amount_off: null, currency: null, duration_in_months: null, ...promo.coupon },
          promotion_code: promo.id, end: null }] : [];
      }
      return redirect(res, opened.return_url);
    }
    if (req.method === "POST" && portal[2]) {
      for (const s of theirs) await setStatus(s, portal[2] === "/cancel" ? "canceled" : "past_due");
      return redirect(res, opened.return_url);
    }
    const listed = theirs.map((s) => `<li>${s.items.data[0].quantity} servers, ${s.status}` +
      `${s.discounts.length ? `, ${escape(s.discounts[0].coupon.name ?? s.discounts[0].coupon.id)}` : ""}</li>`).join("");
    return page(res, "Billing", `<h1>Your plan</h1><ul>${listed || "<li>No plan</li>"}</ul>` +
      `<form method="post" action="${url.pathname}/cancel"><button>Cancel plan</button></form>` +
      `<form method="post" action="${url.pathname}/fail"><button>Make the card fail</button></form>` +
      `<form method="post" action="${url.pathname}/discount"><label>Promotion code <input name="code"></label>` +
      `<button>Apply promotion code</button></form><form method="post" action="${url.pathname}/discount">` +
      `<button>Remove discount</button></form>` +
      `<p><a href="${escape(opened.return_url)}">Return to Weft</a></p>`);
  }
  return refuse(res, 404, "not found");
}

async function controls(req, res, url) {
  const sub = url.pathname.match(/^\/_stand-in\/subscriptions\/(\w+)$/);
  const found = sub && subscriptions.get(sub[1]);
  if (found && req.method === "GET") return send(res, 200, { ...found, prorations: prorations.get(found.id) });
  if (found && req.method === "POST") {
    await setStatus(found, (await readBody(req)).get("status"));
    return send(res, 200, found);
  }
  const expire = url.pathname.match(/^\/_stand-in\/sessions\/(\w+)\/expire$/);
  const session = expire && sessions.get(expire[1]);
  if (session && req.method === "POST") {
    Object.assign(session, { status: "expired", url: null });
    return send(res, 200, shownSession(session));
  }
  if (req.method === "POST" && url.pathname === "/_stand-in/webhook_endpoints") {
    endpoints = JSON.parse(await readText(req)).map(endpoint);
    return send(res, 200, endpoints);
  }
  if (req.method === "POST" && url.pathname === "/_stand-in/webhook_endpoints/key") {
    const { may } = JSON.parse(await readText(req));
    if (!["write", "read", "none", "nothing"].includes(may)) return refuse(res, 400, "may is write, read, none or nothing");
    endpointsKey = may;
    return send(res, 200, { may });
  }
  if (req.method === "POST" && url.pathname === "/_stand-in/events") {
    const { type, sent } = JSON.parse(await readText(req));
    if (typeof type !== "string" || typeof sent !== "boolean") return refuse(res, 400, "type is an event's, sent is true or false");
    if (sent) unsent.delete(type);
    else unsent.add(type);
    return send(res, 200, { unsent: [...unsent] });
  }
  if (req.method === "GET" && url.pathname === "/_stand-in/subscriptions") {
    return send(res, 200, [...subscriptions.values()].map((s) => ({ ...s, prorations: prorations.get(s.id) })));
  }
  return refuse(res, 404, "not found");
}

const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://stand-in");
  const answer = url.pathname.startsWith("/v1/") ? api : url.pathname.startsWith("/_stand-in/") ? controls : pages;
  answer(req, res, url).catch((error) => refuse(res, 500, error.message));
});

if (!SECRET.startsWith("whsec_")) {
  console.error("set STRIPE_WEBHOOK_SECRET to the webhook secret Weft checks (whsec_...)");
  process.exit(2);
}
server.listen(Number(process.argv[2] ?? 4704), "127.0.0.1", () => {
  base = `http://127.0.0.1:${server.address().port}`;
  console.log(`Stripe stand-in on ${base}, sending events to ${WEBHOOK}`);
});
