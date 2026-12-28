// People and servers of their own: someone signing in without a window (redirects followed, forms sent, cookies kept,
// as a browser would), the CLI signed in as them with `weft login`, and a server of their team's, its agent and router
// started from its install script's key.
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { spawn } from "node:child_process";
import { ask, check, CP, E, Failed, quietly, run, SCRATCH, sleep, TREE, until, W, weft, write } from "./lib.mjs";

export const GITHUB = process.env.WALK_GITHUB ?? "http://127.0.0.1:4701";
/** The fields of the first form on a page, or of the first with a field called `field`, as a browser would send them. */
export function form(html, field) {
  const text = (html.match(/<form[\s\S]*?<\/form>/g) ?? []).find((one) => !field || one.includes(`name="${field}"`)) ?? "";
  const attr = (tag, name) => new RegExp(`${name}="([^"]*)"`).exec(tag)?.[1]?.replace(/&#(\d+);/g, (_, n) => String.fromCharCode(n)).replaceAll("&amp;", "&").replaceAll("&quot;", '"');
  const fields = {};
  for (const [tag] of text.matchAll(/<input[^>]*>/g)) if (attr(tag, "name")) fields[attr(tag, "name")] = attr(tag, "value") ?? "";
  return { action: attr(text, "action"), method: (attr(text, "method") ?? "get").toUpperCase(), fields, found: Boolean(text) };
}
/** `weft login` begun on `login`'s machine, by `program`: the page it asks them to open, and how it ended. */
export async function terminal(login, program = W) {
  const config = `${SCRATCH}/config-${login}`;
  fs.rmSync(config, { recursive: true, force: true });
  const child = spawn(program, ["login", "--no-browser"], { env: { ...process.env, WEFT_API_URL: CP, WEFT_CONFIG_DIR: config, WEFT_TOKEN: "" } });
  let out = "";
  child.stdout.on("data", (d) => (out += d));
  child.stderr.on("data", (d) => (out += d));
  const ended = new Promise((yes) => child.on("close", yes));
  const url = await until("the CLI to say where to sign in", async () => /http:\S+\/v1\/auth\/cli\S+/.exec(out)?.[0], { timeout: 15_000, every: 100 });
  const kept = `${config}/credentials.json`;
  return { config, url, ended, said: () => out.trim(), end: () => child.kill(), token: () => (fs.existsSync(kept) ? Object.values(JSON.parse(fs.readFileSync(kept, "utf8")).tokens)[0] : undefined) };
}
export class Person {
  constructor(login) {
    this.login = login;
    this.jar = {};
  }
  #cookies(host) {
    return Object.entries(this.jar[host] ?? {}).map(([k, v]) => `${k}=${v}`).join("; ");
  }
  /** One request with their cookies; redirects are followed unless `follow` is false. */
  async open(url, { method = "GET", body, headers = {}, follow = true, ...rest } = {}) {
    for (let hops = 0; hops < 12; hops += 1) {
      const at = new URL(url);
      const cookie = this.#cookies(at.host);
      const answer = await ask(url, {
        method,
        body,
        who: this.login,
        headers: { ...(cookie ? { cookie } : {}), ...(method === "GET" ? {} : { origin: at.origin }), ...headers },
        ...rest,
      });
      for (const set of [answer.headers["set-cookie"] ?? []].flat()) {
        const [pair, ...attrs] = set.split(";").map((p) => p.trim());
        const [name, ...value] = pair.split("=");
        const gone = attrs.some((a) => /^max-age=0$/i.test(a)) || !value.join("=");
        (this.jar[at.host] ??= {})[name] = value.join("=");
        if (gone) delete this.jar[at.host][name];
      }
      // A page that goes on by itself after a moment is followed as a browser does.
      const [, after, next] = /^(\d+)\s*;\s*url=(.+)$/i.exec(answer.headers.refresh ?? "") ?? [];
      const moved = [301, 302, 303, 307, 308].includes(answer.status);
      if (!follow || !(moved || next)) return Object.assign(answer, { url });
      if (next) await sleep(Number(after) * 1000);
      url = new URL(next ?? answer.headers.location, url).href;
      if (next || answer.status === 303 || answer.status === 302) [method, body] = ["GET", undefined];
      headers = {};
    }
    throw new Failed(`${this.login} was sent on more than twelve times, last to ${url}`);
  }
  /** Signs in through the GitHub stand-in wherever `url` leads there, and comes back. */
  async through(url, options = {}) {
    const page = await this.open(url, options);
    if (!page.url.startsWith(`${GITHUB}/login/oauth/authorize`)) return page;
    const { fields } = form(page.text);
    return this.open(`${GITHUB}/login/oauth/approve?${new URLSearchParams({ ...fields, login: this.login })}`, options.short ? { short: options.short } : {});
  }
  /** On a page that goes on to GitHub to ask who they are (`asked`, not followed), they say so: where that leads outside the control plane. */
  confirms(asked) {
    const next = (page) => page.headers.location ?? /url=(.+)$/i.exec(page.headers.refresh ?? "")?.[1];
    check(next(asked), `${this.login} is sent nowhere from ${asked.url}: ${asked.status}`);
    return quietly(async () => {
      const { fields } = form((await this.open(new URL(next(asked), asked.url).href)).text);
      let to = `${GITHUB}/login/oauth/approve?${new URLSearchParams({ ...fields, login: this.login })}`;
      do {
        const page = await this.open(to, { follow: false });
        check(next(page), `${this.login} is sent nowhere from ${new URL(to).pathname}: ${page.status} ${page.text.slice(0, 300)}`);
        to = new URL(next(page), to).href;
      } while (new URL(to).origin === new URL(asked.url).origin);
      return to;
    });
  }
  signIn = () => quietly(() => this.through(`${CP}/v1/auth/github?next=%2F`));
  /** A call of the dashboard's: with their session, from the control plane's own pages. */
  api(method, at, body, options = {}) {
    return this.open(`${CP}${at}`, { method, follow: false, ...(body === undefined ? {} : { body: JSON.stringify(body), headers: { "content-type": "application/json", ...options.headers } }), ...options });
  }
  /** Asked onto a team, they say so on the page that says who asks: onto it (`team`), or one of their own (`own`). */
  async answers(page, which = "team") {
    const { action, fields, found } = form(page.text, which);
    check(found && action === "/v1/auth/join", `no such button on ${page.url}: ${page.text.slice(0, 300)}`);
    return quietly(() => this.open(`${CP}${action}`, { method: "POST", body: new URLSearchParams(fields).toString(), headers: { "content-type": "application/x-www-form-urlencoded" } }));
  }
  /**
   * `weft login` on their machine, confirmed in their browser and there at GitHub; answers their token, how the CLI ended and, where a team
   * had asked them, the page that said so, answered with `which`. `program` is the `weft` that signs in.
   */
  async login_({ which, program } = {}) {
    const cli = await terminal(this.login, program);
    try {
      let page = await quietly(() => this.through(cli.url));
      const asked = /\/v1\/auth\/join\b/.test(page.url) ? page.text : undefined;
      if (asked) page = await this.answers(page, which);
      const { action, fields, found } = form(page.text);
      check(found && action === "/v1/auth/cli", `no "Sign the CLI in" on ${page.url}: ${page.text.slice(0, 300)}`);
      const back = await quietly(() => this.through(`${CP}${action}`, { method: "POST", body: new URLSearchParams(fields).toString(), headers: { "content-type": "application/x-www-form-urlencoded" } }));
      // The CLI waits ten minutes for a browser that does not come back.
      check(new URL(back.url).pathname === "/callback", `${this.login} was not sent back to the CLI, but to ${back.url}: ${back.status} ${back.text.slice(0, 300)}`);
      const code = await cli.ended;
      return { code, out: cli.said(), page: back.text, asked, token: cli.token(), config: cli.config };
    } finally {
      cli.end();
    }
  }
}
/** Someone on a team of their own (the control plane is open to sign-up), with a token `weft login` gave them. */
export async function newcomer(login) {
  const person = new Person(login);
  const signed = await person.login_();
  check(signed.token, `${login} has no token: ${signed.out}`);
  person.token = signed.token;
  person.weft = (args, options = {}) => weft(args, { token: person.token, as: login, ...options });
  return person;
}

/** A made-up host's folder `at` over this machine's: its files beside those here, each folder in it in place of the one here. */
const laid = (host, at) => [
  `mount -t overlay overlay -o "lowerdir=${host}/${at}:/${at}" "/${at}"`,
  ...fs.readdirSync(`${host}/${at}`, { withFileTypes: true }).filter((one) => one.isDirectory()).map((one) => `mount --bind "${host}/${at}/${one.name}" "/${at}/${one.name}"`),
];
/**
 * Cgroups that are `name`'s alone over this machine's (v2's one tree, or v1's, a hierarchy each): two servers here that
 * both run one deployment, as while it is promoted or moved, would else make one cgroup between them, which runc refuses.
 */
const CGROUPS = "/sys/fs/cgroup";
const ownTree = (name) => [
  // What its children may be held to is given from the top down; a machine that gives less says so at the first limit.
  `for one in $(cat ${CGROUPS}/cgroup.controllers); do echo "+$one" > ${CGROUPS}/cgroup.subtree_control || true; done`,
  `mkdir -p "${CGROUPS}/walk-${name}"`,
  `mount --bind "${CGROUPS}/walk-${name}" ${CGROUPS}`,
];
const ownHierarchies = (name) => fs.readdirSync(CGROUPS).filter((one) => !["systemd", "unified"].includes(one)).map((one) => `${CGROUPS}/${one}`)
  .flatMap((at) => [`mkdir -p "${at}/walk-${name}"`, ...(at.endsWith("cpuset") ? [`cat "${at}/cpuset.cpus" > "${at}/walk-${name}/cpuset.cpus"`, `cat "${at}/cpuset.mems" > "${at}/walk-${name}/cpuset.mems"`] : []), `mount --bind "${at}/walk-${name}" "${at}"`]);
const cgroupsOf = (name) => (fs.existsSync(`${CGROUPS}/cgroup.controllers`) ? ownTree(name) : ownHierarchies(name));
/** A program of a server's, started as systemd would, its output in the stack's folder. */
function start(program, env, log, { dns, host, cgroups } = {}) {
  const out = fs.openSync(`${E}/${log}`, "a");
  const begin = `umask 022; exec "${TREE}/target/debug/${program}"`;
  // With name servers of its own, or a host's files of its own, in a view of this machine's files that is its alone.
  const own = `${E}/walk/resolv-${log}`;
  if (dns) fs.writeFileSync(own, `nameserver ${dns}\noptions timeout:2 attempts:3\n`);
  const view = [
    ...(cgroups ? cgroupsOf(cgroups) : []),
    ...(dns ? [`mount --bind "${own}" /etc/resolv.conf`] : []),
    ...(host ? ["etc", "run", "usr/bin", "var/lib"].filter((at) => fs.existsSync(`${host}/${at}`)).flatMap((at) => laid(host, at)) : []),
    // What own-view.sh put in pasta's place is under what was just laid over its folder.
    ...(host && process.env.WALK_NO_IPV6 ? ["mount --bind /media/given /usr/bin/pasta"] : []),
  ];
  const [command, args] = view.length > 0 ? ["unshare", ["--mount", "--propagation", "private", "sh", "-c", `set -e; ${view.join("; ")}; ${begin}`]] : ["sh", ["-c", begin]];
  const child = spawn(command, args, { cwd: E, env: { ...process.env, ...env }, detached: true, stdio: ["ignore", out, out] });
  child.unref();
  fs.writeFileSync(`${E}/walk/pids/${log}`, String(child.pid));
  return child;
}
const gone = (child) => child.exitCode !== null || child.signalCode !== null;
/**
 * One agent of the walk's starts at a time: each makes a container and a build first, to see whether it can, and has 40
 * seconds to say so on a machine every area works on. Their names are no reason: no two checks share one.
 */
export async function alone(fn) {
  const at = `${E}/walk/starting`;
  await until("the other agents to have started", async () => { fs.mkdirSync(at); return true; }, { timeout: 60_000, every: 50 });
  try {
    return await fn();
  } finally {
    fs.rmdirSync(at);
  }
}
export class Server {
  constructor({ id, key, name, address, memory = 8192, acme, internet, plain, host, cgroups, env = {} }) {
    Object.assign(this, { id, key, name, address, memory, acme, internet, plain, host, cgroups, env, data: `${E}/data-${name}` });
    fs.mkdirSync(this.data, { recursive: true });
    fs.chmodSync(this.data, 0o711);
    // Areas run side by side: two that called a server the same would give two agents one folder.
    const [mine, by] = [path.basename(process.argv[1]), `${this.data}/walked-by`];
    if (!fs.existsSync(by)) fs.writeFileSync(by, mine);
    check(fs.readFileSync(by, "utf8") === mine, `a server called ${name} is another area's: ${fs.readFileSync(by, "utf8")}`);
  }
  agent(key = this.key) {
    this.key = key;
    this.running = start("weft-agent", {
      WEFT_CONTROL_PLANE: CP, WEFT_SERVER_ID: this.id, WEFT_AGENT_TOKEN: key, WEFT_DATA_DIR: this.data, WEFT_GIT_BASE: GITHUB,
      WEFT_MEMORY_MB: String(this.memory), WEFT_SCREENSHOT_IMAGE: "", WEFT_ROUTER_URL: `http://${this.address}:8080`, WEFT_PUBLIC_ADDRESS: this.address, WEFT_TOKEN: "",
      // Its own router is never asked through a proxy to the internet, which this sandbox has.
      ...Object.fromEntries(["NO_PROXY", "no_proxy"].map((name) => [name, `${process.env[name] ?? "127.0.0.1,localhost"},${this.address}`])), ...this.env,
    }, `agent-${this.name}.log`, { host: this.host, cgroups: this.cgroups && this.name });
    return this;
  }
  /** Its agent, started, or started again, and past its own looks at what this machine can do. */
  starts = (key = this.key) => alone(async () => {
    // One log for every time it starts: what it said before is not this time's.
    const log = `${E}/agent-${this.name}.log`;
    const before = fs.existsSync(log) ? this.said().length : 0;
    const now = () => this.said().slice(before);
    this.agent(key);
    await until(`${this.name}'s agent to say how apps run`, async () => /^ *[A-Z]+ builds run/m.test(now()), { timeout: 40_000, every: 50 });
    check(!/apps run as plain processes/.test(now()), `${this.name}'s agent makes no containers: ${/apps run.*/.exec(now())}`);
    return this;
  });
  router() {
    this.routing = start("weft-router", {
      WEFT_DATA_DIR: this.data, WEFT_ROUTER_LISTEN: `${this.address}:8080`, ...(this.plain ? {} : { WEFT_ROUTER_TLS_LISTEN: `${this.address}:8443` }), WEFT_ROUTER_SCHEME: this.acme || this.internet ? "https" : "http",
      WEFT_ACME_DIRECTORY: this.acme ?? this.internet?.acme ?? "http://127.0.0.1:9/directory",
      ...(this.acme ? { WEFT_ACME_ROOT: `${E}/ca/ca.pem` } : {}), ...(this.internet ? { SSL_CERT_FILE: `${E}/ca/ca.pem` } : { WEFT_TRUSTED_PROXIES: "127.0.0.9/32" }), WEFT_TOKEN: "",
    }, `router-${this.name}.log`, { dns: this.internet?.dns });
    return this;
  }
  async stop(which = ["running", "routing"], signal = "SIGTERM") {
    for (const one of which) {
      const child = this[one];
      if (!child || gone(child)) continue;
      child.kill(signal);
      await until(`${this.name}'s ${one === "running" ? "agent" : "router"} to stop`, async () => gone(child), { timeout: 60_000, every: 100 });
    }
  }
  /** Gone at once, as when the machine is: its agent, its router and its apps' containers. */
  async die() {
    await this.stop(["running", "routing"], "SIGKILL");
    const state = `${this.data}/containers/state`;
    const ids = (await quietly(() => run("runc", ["--root", state, "list", "-q"]))).out.split("\n").filter(Boolean);
    for (const id of ids) await quietly(() => run("runc", ["--root", state, "delete", "--force", id]));
  }
  /** What its agent (or its router) has printed. */
  said = (which = "agent") => fs.readFileSync(`${E}/${which}-${this.name}.log`, "utf8");
  /** The key the agent holds now: its own, once it has traded the install's for one. */
  held = () => fs.readFileSync(`${this.data}/server-key`, "utf8").trim();
  /** A visitor of this server's. */
  visit = (host, at = "/", options = {}) => ask(`http://${host}${at}`, { to: `${this.address}:8080`, ...options });
}
/** A key and a certificate for `host` from the stack's throwaway authority, good for 30 days. */
export async function certificate(host) {
  const at = `${SCRATCH}/cert-${host}`;
  fs.mkdirSync(at, { recursive: true });
  fs.writeFileSync(`${at}/ext`, `subjectAltName=DNS:${host}\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n`);
  const openssl = (...args) => quietly(() => run("openssl", args, { cwd: at }));
  await openssl("req", "-new", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-subj", `/CN=${host}`, "-keyout", "key.pem", "-out", "req.pem");
  await openssl("x509", "-req", "-in", "req.pem", "-CA", `${E}/ca/ca.pem`, "-CAkey", `${E}/ca/ca.key`, "-CAcreateserial", "-days", "30", "-extfile", "ext", "-out", "cert.pem");
  return { cert: fs.readFileSync(`${at}/cert.pem`, "utf8"), key: fs.readFileSync(`${at}/key.pem`, "utf8") };
}
/** One for `host` where a router keeps those the ACME client got it. */
async function certify(data, host) {
  const { cert, key } = await certificate(host);
  fs.mkdirSync(`${data}/certs`, { recursive: true, mode: 0o700 });
  fs.writeFileSync(`${data}/certs/${host}.json`, JSON.stringify({ chain_pem: cert, key_pem: key, not_after: Date.now() + 29 * 86_400_000 }), { mode: 0o600 });
}
/** An install script in short: how long it is, and the lines that hold what was made for this server. */
export const settings = (script) => `a script of ${script.split("\n").length > 100 ? "over a hundred" : script.split("\n").length} lines that sets\n${script.split("\n").filter((l) => /^\s*(export )?WEFT_[A-Z_]+=/.test(l)).slice(0, 14).join("\n")}`;
/** The key in a server's install script, made for the install, and the script. */
export async function installKey(person, id) {
  const script = await person.weft(["servers", "install-script", id], { code: 0, short: settings });
  const key = /^\s*WEFT_AGENT_TOKEN=['"]?([^\s'"$]{20,})/m.exec(script.out)?.[1];
  check(key, "no key of its own in the install script");
  return { key, script: script.out };
}
/**
 * Connects a server for `person` and starts its agent and router from its install script's key.
 * `acme`: a directory whose authority is known to be a test's, which is asked for any name whatever DNS says. `internet`:
 * `{ acme, dns }`, an authority taken for a public one, and the name server at `dns`, port 53, that this server asks.
 * `plain`: over HTTP alone, as srv_a: a browser signs in to a preview of its on the port it asked. `env`: more of its agent's settings. `cgroups`: of its own, for one that will run what another here runs too. `host`: a folder whose `etc`, `run`, `usr/bin` and `var/lib` its agent finds laid over this machine's (`laid`).
 */
export async function server(person, { name, address, memory, acme, internet, plain, host, cgroups, env, certified = [] }) {
  // Nothing takes SSH there, so its key is kept: given up, it would go, and be written down, at a moment of its own.
  const connected = await person.weft(["--json", "servers", "connect", address, "--user", "deploy", "--port", "2222", "--keep-key"], { code: 0 });
  const said = connected.json();
  const id = said.id ?? said.server?.id;
  check(id, `no id in ${connected.out.slice(0, 300)}`);
  const { key, script } = await installKey(person, id);
  const made = new Server({ id, key, name, address, memory, acme, internet, plain, host, cgroups, env });
  for (const host of certified) await certify(made.data, host);
  made.router();
  await made.starts();
  made.script = script;
  // With what its agent finds of its hygiene, which it sends a moment later and every list of servers tells from then on.
  await until(`${name} to call in`, async () => {
    const list = (await person.weft(["--json", "servers", "list"], { code: 0 })).json();
    return (list.servers ?? list).find((s) => s.id === id && (s.online ?? s.status === "online") && s.hygiene);
  }, { timeout: 90_000 });
  return made;
}
export { http, sleep, write };
