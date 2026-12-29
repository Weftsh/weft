#!/usr/bin/env node
// A cloud stand-in for the dashboard's browser tests and the flows in docs/e2e.md: the calls Weft makes to Hetzner
// Cloud's API (create a server, read one, list Weft's servers by label, delete one, and the price list, which has
// cx22 at €4.51 a month with tax in every location; and make, read, assign and delete a Floating IP, for edge mode),
// and to DigitalOcean's and Vultr's (create a droplet or an instance, list Weft's by tag, delete one, and the sizes or
// plans, which have s-2vcpu-4gb at $24 and vc2-2c-4gb at $20 a month in every region, beside a smaller and a larger size). Each provider's accounts are
// kept apart, each account's servers and Floating IPs under its token: in memory, and in the file given, if one is, which
// the next one started on it reads. That file holds what the user data does, so only its owner may read it. A token that starts with `bad-` is
// refused, as each provider refuses one it does not know, and a location it does not have is refused in its words.
// The servers it "makes" never boot, so they never call in: they stay provisioning, unless an agent is started with
// the id Weft gave one. For a flow that runs a Hetzner server's first boot by hand, it keeps the user data each was
// made with and hands it back under the account's token (`GET /stand-in/servers/<id>/user-data`), as no provider
// does: it holds the agent's token, so write it to a file only you can read and never print it. It goes wrong once when
// told to (`POST /stand-in/next` with the account's token and `{"create": "lost"}`, a server made whose answer never
// comes, or `{"destroy": "refused"}`, a server that stays). Floating IPs are 95.217.0.50 up, public, so a control plane publishes them. Never for
// production. WEFT_E2E_CLOUD_NET=95.217.0 gives Hetzner's servers addresses there, their number last, in place of
// 203.0.113's, and WEFT_E2E_CLOUD_ROUTES=<file> routes a Floating IP on this machine to the server it is assigned to, before
// the assignment is answered (`ip route`, so as root): for a flow whose servers are on this machine, each in a network
// of its own (tools/e2e/edge.sh). It adds a line to the file for each: "<milliseconds since 1970> <server>". Point a
// control plane at it with
//   WEFT_HETZNER_API_URL=http://127.0.0.1:4702 WEFT_DIGITALOCEAN_API_URL=http://127.0.0.1:4702 \
//   WEFT_VULTR_API_URL=http://127.0.0.1:4702
// Usage: node tools/e2e/cloud.mjs [port] [file]   (4702 by default; 0 picks one and prints it)

import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import http from "node:http";

const LOCATIONS = new Set(["fsn1", "nbg1", "hel1", "ash", "hil", "sin"]);

// Hetzner's server types, as `GET /v1/server_types` and `GET /v1/pricing` show them: cx22 at €4.51 a month with tax,
// cx32 at €8.99 and cx42 at €17.49, all x86, in every location; cax11 is Arm and cx21 deprecated, so Weft lists
// neither.
const SERVER_TYPES = [
  { name: "cx22", cores: 2, memory: 4, disk: 40, architecture: "x86", gross: "4.5101000000" },
  { name: "cx32", cores: 4, memory: 8, disk: 80, architecture: "x86", gross: "8.9900000000" },
  { name: "cx42", cores: 8, memory: 16, disk: 160, architecture: "x86", gross: "17.4900000000" },
  { name: "cax11", cores: 2, memory: 4, disk: 40, architecture: "arm", gross: "3.7900000000" },
  { name: "cx21", cores: 2, memory: 4, disk: 40, architecture: "x86", deprecated: true, gross: "5.0000000000" },
];

/** The first three numbers of the address each of Hetzner's servers gets. */
const NET = process.env.WEFT_E2E_CLOUD_NET || "203.0.113";

const FILE = process.argv[3];
const kept = FILE && existsSync(FILE) ? JSON.parse(readFileSync(FILE, "utf8")) : {};
const read = (accounts = []) => new Map(accounts.map(([account, things]) => [account, new Map(things)]));

/** token → id → server */
const accounts = read(kept.accounts);
/** token → id → Floating IP */
const addresses = read(kept.addresses);
/** "provider token" → id → server, for DigitalOcean and Vultr */
const others = read(kept.others);
let next = kept.next ?? 1;

let written;
/** Writes what there is now to the file, whole or not at all. Every way a call can end goes through here first. */
const keep = () => {
  if (!FILE) return;
  const listed = (things) => [...things].map(([account, held]) => [account, [...held]]);
  const now = JSON.stringify({
    next,
    accounts: listed(accounts),
    addresses: listed(addresses),
    others: listed(others),
  });
  if (now === written) return;
  writeFileSync(`${FILE}.new`, now, { mode: 0o600 });
  renameSync(`${FILE}.new`, FILE);
  written = now;
};
keep();
/** token → what goes wrong with its next create or destroy, whichever provider it is for. */
const wrong = new Map();
/** Whether `what` is to go wrong now for `token`, as `how`; it is asked for once. */
const goesWrong = (token, what, how) => {
  if (wrong.get(token)?.[what] !== how) return false;
  delete wrong.get(token)[what];
  return true;
};

const send = (res, status, body) => {
  keep();
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};
const sendNothing = (res) => {
  keep();
  res.writeHead(204);
  res.end();
};
/** What was asked for is done, and its answer never comes. */
const lose = (req) => {
  keep();
  req.socket.destroy();
};
/**
 * One page of `all`, ten at most as `per_page` asks, from the page or the cursor asked for, and what asks for the next:
 * a number for Hetzner and DigitalOcean, a cursor for Vultr, and nothing after the last.
 */
const paged = (url, all) => {
  const most = Math.min(Number(url.searchParams.get("per_page") ?? 10) || 10, 10);
  const page = Number(url.searchParams.get("page") ?? url.searchParams.get("cursor")?.replace("next__", "") ?? 1);
  const more = page * most < all.length;
  return { listed: all.slice((page - 1) * most, page * most), most, page, next: more ? page + 1 : null };
};
/** Hetzner's `meta` for a page. */
const pagination = ({ most, page, next: next_page }) => ({ pagination: { page, per_page: most, next_page } });
const refuse = (res, status, code, message) => send(res, status, { error: { code, message } });

const readBody = (req) =>
  new Promise((resolve) => {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => resolve(body));
  });

/** As Hetzner shows a server: what Weft reads of it. */
const shown = (s) => ({
  id: s.id,
  name: s.name,
  status: "initializing",
  labels: s.labels,
  public_net: { ipv4: { ip: s.ip } },
  datacenter: { location: { name: s.location } },
});

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://stand-in");
  const token = (req.headers.authorization ?? "").replace(/^Bearer /, "");
  if (req.method === "POST" && url.pathname === "/stand-in/next") {
    wrong.set(token, { ...wrong.get(token), ...JSON.parse(await readBody(req)) });
    return send(res, 200, wrong.get(token));
  }
  if (url.pathname.startsWith("/v2/")) return elsewhere(req, res, url, token);
  if (!token || token.startsWith("bad-")) return refuse(res, 401, "unauthorized", "unable to authenticate");
  if (!accounts.has(token)) accounts.set(token, new Map());
  const servers = accounts.get(token);
  if (!addresses.has(token)) addresses.set(token, new Map());
  const floating = addresses.get(token);

  if (req.method === "GET" && url.pathname === "/v1/pricing") {
    const server_types = SERVER_TYPES.map((t) => ({
      name: t.name,
      prices: [...LOCATIONS].map((location) => ({ location, price_monthly: { net: "3.7900000000", gross: t.gross } })),
    }));
    return send(res, 200, { pricing: { currency: "EUR", server_types } });
  }
  if (req.method === "GET" && url.pathname === "/v1/server_types") {
    const server_types = SERVER_TYPES.map((t) => ({
      name: t.name,
      cores: t.cores,
      memory: t.memory,
      disk: t.disk,
      architecture: t.architecture,
      deprecated: t.deprecated ?? false,
      deprecation: null,
      locations: [...LOCATIONS].map((name) => ({ name, available: true })),
    }));
    const page = paged(url, server_types);
    return send(res, 200, { server_types: page.listed, meta: pagination(page) });
  }
  if (req.method === "GET" && url.pathname === "/v1/servers") {
    const label = url.searchParams.get("label_selector") ?? "";
    const listed = [...servers.values()].filter((s) => !label || label in s.labels);
    const page = paged(url, listed);
    return send(res, 200, { servers: page.listed.map(shown), meta: pagination(page) });
  }
  if (req.method === "POST" && url.pathname === "/v1/servers") {
    let body;
    try {
      body = JSON.parse(await readBody(req));
    } catch {
      return refuse(res, 400, "json_error", "invalid JSON");
    }
    if (!LOCATIONS.has(body.location)) return refuse(res, 422, "invalid_input", `location '${body.location}' not found`);
    const id = next++;
    const made = { id, name: String(body.name), labels: body.labels ?? {}, location: body.location, ip: `${NET}.${id % 250}` };
    made.userData = String(body.user_data ?? "");
    servers.set(id, made);
    if (goesWrong(token, "create", "lost")) return lose(req);
    return send(res, 201, { server: shown(made), action: { id, command: "create_server", status: "running" } });
  }
  const booted = url.pathname.match(/^\/stand-in\/servers\/(\d+)\/user-data$/);
  if (req.method === "GET" && booted) {
    const found = servers.get(Number(booted[1]));
    if (!found) return refuse(res, 404, "not_found", "server not found");
    res.writeHead(200, { "content-type": "text/plain" });
    return res.end(found.userData);
  }
  const one = url.pathname.match(/^\/v1\/servers\/(\d+)$/);
  if (req.method === "GET" && one) {
    const found = servers.get(Number(one[1]));
    return found ? send(res, 200, { server: shown(found) }) : refuse(res, 404, "not_found", "server not found");
  }
  if (req.method === "DELETE" && one) {
    if (goesWrong(token, "destroy", "refused")) return refuse(res, 423, "locked", "server is locked");
    if (!servers.delete(Number(one[1]))) return refuse(res, 404, "not_found", "server not found");
    for (const ip of floating.values()) if (ip.server === Number(one[1])) ip.server = null;
    return send(res, 200, { action: { id: next++, command: "delete_server", status: "running" } });
  }
  if (req.method === "POST" && url.pathname === "/v1/floating_ips") {
    let body;
    try {
      body = JSON.parse(await readBody(req));
    } catch {
      return refuse(res, 400, "json_error", "invalid JSON");
    }
    if (!LOCATIONS.has(body.home_location)) {
      return refuse(res, 422, "invalid_input", `location '${body.home_location}' not found`);
    }
    const id = next++;
    const made = { id, ip: `95.217.0.${50 + (id % 200)}`, server: null, type: "ipv4", description: body.description ?? "" };
    floating.set(id, made);
    return send(res, 201, { floating_ip: made });
  }
  if (req.method === "GET" && url.pathname === "/v1/floating_ips") {
    const all = [...floating.values()];
    return send(res, 200, { floating_ips: all, meta: { pagination: { page: 1, next_page: null } } });
  }
  const ip = url.pathname.match(/^\/v1\/floating_ips\/(\d+)(\/actions\/assign)?$/);
  const address = ip && floating.get(Number(ip[1]));
  if (ip && !address) return refuse(res, 404, "not_found", "floating IP not found");
  if (req.method === "GET" && ip && !ip[2]) return send(res, 200, { floating_ip: address });
  if (req.method === "DELETE" && ip && !ip[2]) {
    floating.delete(address.id);
    return sendNothing(res);
  }
  if (req.method === "POST" && ip?.[2]) {
    const body = JSON.parse((await readBody(req)) || "{}");
    if (!servers.has(Number(body.server))) return refuse(res, 404, "not_found", "server not found");
    const routes = process.env.WEFT_E2E_CLOUD_ROUTES;
    if (routes) {
      // The time before it, so that no connection made to the new server is ever taken for one that this cut.
      const at = Date.now();
      execFileSync("ip", ["route", "replace", `${address.ip}/32`, "via", servers.get(Number(body.server)).ip]);
      appendFileSync(routes, `${at} ${Number(body.server)}\n`);
    }
    address.server = Number(body.server);
    return send(res, 201, { action: { id: next++, command: "assign_floating_ip", status: "running" } });
  }
  return refuse(res, 404, "not_found", "not found");
});

/** DigitalOcean's droplets and Vultr's instances, which Weft reaches under /v2: an account per provider and token. */
const DO_REGIONS = new Set(["nyc1", "nyc3", "sfo3", "ams3", "fra1", "lon1", "sgp1", "tor1", "blr1", "syd1"]);
const VULTR_REGIONS = new Set(
  ["ewr", "ord", "dfw", "sea", "lax", "atl", "ams", "lhr", "fra", "sjc", "syd", "nrt", "sgp"],
);

/** As DigitalOcean shows a droplet, and Vultr an instance: what Weft reads of each. */
const droplet = (s) => ({
  id: s.id,
  name: s.name,
  status: "new",
  tags: s.tags,
  region: { slug: s.region },
  networks: { v4: [{ ip_address: s.ip, type: "public" }] },
});
const instance = (s) => ({ id: s.id, label: s.name, status: "pending", tags: s.tags, region: s.region, main_ip: s.ip });

async function elsewhere(req, res, url, token) {
  const vultr = /^\/v2\/(instances|plans)/.test(url.pathname);
  const [regions, sizes] = vultr
    ? [VULTR_REGIONS, [
        { id: "vc2-1c-2gb", vcpu_count: 1, ram: 2048, disk: 55, monthly_cost: 10, type: "vc2" },
        { id: "vc2-2c-4gb", vcpu_count: 2, ram: 4096, disk: 80, monthly_cost: 20, type: "vc2" },
        { id: "vc2-4c-8gb", vcpu_count: 4, ram: 8192, disk: 160, monthly_cost: 40, type: "vc2" },
      ]]
    : [DO_REGIONS, [
        { slug: "s-1vcpu-2gb", vcpus: 1, memory: 2048, disk: 50, price_monthly: 12, available: true },
        { slug: "s-2vcpu-4gb", vcpus: 2, memory: 4096, disk: 80, price_monthly: 24, available: true },
        { slug: "s-4vcpu-8gb", vcpus: 4, memory: 8192, disk: 160, price_monthly: 48, available: true },
      ]];
  const no = (status, message) => {
    const id = status === 401 ? "Unauthorized" : "not_found";
    return send(res, status, vultr ? { error: message, status } : { id, message });
  };
  if (!token || token.startsWith("bad-")) {
    return no(401, vultr ? "Invalid API token." : "Unable to authenticate you");
  }
  const key = `${vultr ? "vultr" : "digitalocean"} ${token}`;
  if (!others.has(key)) others.set(key, new Map());
  const servers = others.get(key);
  // DigitalOcean gives the next page's address, Vultr a cursor for it.
  const answer = (what, all) => {
    const page = paged(url, all);
    const next = page.next && `https://api.digitalocean.com${url.pathname}?page=${page.next}&per_page=${page.most}`;
    if (vultr) {
      const links = { next: page.next ? `next__${page.next}` : "", prev: "" };
      return send(res, 200, { [what]: page.listed, meta: { total: all.length, links } });
    }
    return send(res, 200, { [what]: page.listed, links: next ? { pages: { next } } : {}, meta: { total: all.length } });
  };
  const [kind, shown, tagged] = vultr ? ["instances", instance, "tag"] : ["droplets", droplet, "tag_name"];
  if (req.method === "GET" && url.pathname === (vultr ? "/v2/plans" : "/v2/sizes")) {
    const listed = sizes.map((size) => ({ ...size, [vultr ? "locations" : "regions"]: [...regions] }));
    return answer(vultr ? "plans" : "sizes", listed);
  }
  if (req.method === "GET" && url.pathname === `/v2/${kind}`) {
    const tag = url.searchParams.get(tagged);
    const listed = [...servers.values()].filter((s) => !tag || s.tags.includes(tag));
    return answer(kind, listed.map(shown));
  }
  if (req.method === "POST" && url.pathname === `/v2/${kind}`) {
    let body;
    try {
      body = JSON.parse(await readBody(req));
    } catch {
      return no(400, "invalid JSON");
    }
    if (!regions.has(body.region)) {
      if (vultr) return no(400, "Invalid region.");
      return send(res, 422, { id: "unprocessable_entity", message: "Region is not available" });
    }
    const n = next++;
    const id = vultr ? `cb676a46-66fd-4dfb-b839-${String(n).padStart(12, "0")}` : n;
    const name = String(vultr ? body.label : body.name);
    const made = { id, name, tags: body.tags ?? [], region: body.region, ip: `203.0.113.${n % 250}` };
    servers.set(String(id), made);
    if (goesWrong(token, "create", "lost")) return lose(req);
    return send(res, 202, { [vultr ? "instance" : "droplet"]: shown(made) });
  }
  const one = url.pathname.match(new RegExp(`^/v2/${kind}/([^/]+)$`));
  if (req.method === "DELETE" && one) {
    if (goesWrong(token, "destroy", "refused")) return no(422, vultr ? "Server is currently locked" : "Droplet already has a pending event.");
    if (!servers.delete(one[1])) return no(404, "The resource you were accessing could not be found.");
    return sendNothing(res);
  }
  return no(404, "The resource you were accessing could not be found.");
}

server.listen(Number(process.argv[2] ?? 4702), "127.0.0.1", () => {
  console.log(`Cloud stand-in (Hetzner, DigitalOcean, Vultr) on http://127.0.0.1:${server.address().port}`);
});
