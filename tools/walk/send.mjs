// Sending: a request, a visitor's request, a call to the API, a program, a `weft` command. Each is written down so that
// it can be sent again (recorded.mjs reads them back): a request on lines that begin with `>`, a command on one that
// begins with `$`, what it needs besides (who sends it, where to, its input) under it, and what came back indented.
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import path from "node:path";
import { CP, operator, PATIENCE, SCRATCH, sleep, W } from "./stack.mjs";
import { normalise } from "./normalise.mjs";
import { Failed, quietly, within, write } from "./transcript.mjs";

const HIDDEN = new Set(["date", "connection", "keep-alive", "transfer-encoding", "etag", "last-modified", "content-length", "age"]);
const printable = (text) => !/[\u0000-\u0008\ufffd]/.test(text.slice(0, 400));
const indented = (text) => text.replace(/\s+$/, "").split("\n").map((line) => (line ? `  ${line}` : "")).join("\n");
// Servers, webhooks and tokens are listed in the order of their ids (`ORDER BY id`), which are made up for the run: that
// order says nothing, so each such list is written down in the order of what it holds.
const DRAWN = /^(srv|whook|tok)_[a-z0-9]{16}\b/;
/** The apps on a server, in the order of their projects' ids, in the line under it. */
const APPS = /^(\s+)([^;]+, [^;]+)(?=; \d+ (?:running|idle))/;
const inOrder = (all) => all.map((one) => [normalise(typeof one === "string" ? one : JSON.stringify(one)), one]).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([, one]) => one);
const settledJson = (said) => {
  if (Array.isArray(said)) return (said.length > 1 && said.every((one) => DRAWN.test(one?.id)) ? inOrder(said) : said).map(settledJson);
  if (said && typeof said === "object" && /^srv_/.test(said.id) && Array.isArray(said.apps)) return { ...said, apps: inOrder(said.apps) };
  if (said && typeof said === "object") return Object.fromEntries(Object.entries(said).map(([k, v]) => [k, settledJson(v)]));
  return said;
};
/** What the CLI prints, or an answer in JSON, with each list of what is `DRAWN` in the order of what it holds. */
export function settledLists(text) {
  if (/^\s*[[{]/.test(text)) {
    try {
      const [said, was] = [settledJson(JSON.parse(text)), JSON.stringify(JSON.parse(text))];
      // One that needs no other order stays as it was sent, spaces and all; one that does keeps how it was set out.
      if (JSON.stringify(said) === was) return text;
      return JSON.stringify(said, null, /^\s*[[{]\n( +)/.exec(text)?.[1]) + /\s*$/.exec(text)[0];
    } catch {}
  }
  // In a table, the lines under one that begins with an id, set in from it, are that one's.
  const [out, block] = [[], []];
  const end = () => out.push(...inOrder(block.splice(0)));
  for (const line of text.split("\n")) {
    if (DRAWN.test(line)) block.push(line);
    else if (block.length && /^\s+\S/.test(line)) block.push(`${block.pop()}\n${line.replace(APPS, (_, before, apps) => before + inOrder(apps.split(", ")).join(", "))}`);
    else (end(), out.push(line));
  }
  end();
  return out.join("\n");
}
/** What came back, as a person reads it: JSON a field a line, and no more than `max` of it. */
export function shownBody(text, max) {
  text = settledLists(text);
  if (/^\s*[[{]/.test(text) && text.length > 100) {
    try {
      text = JSON.stringify(JSON.parse(text), null, 1);
    } catch {}
  }
  if (text.length <= max) return indented(text);
  return `${indented(normalise(text).slice(0, max))}\n  (and more)`;
}
/** A list's lines in one order, its heading kept first: what a list is sorted by may be made up for the run. */
export const sorted = (text) => {
  const [head, ...rest] = text.replace(/\s+$/, "").split("\n");
  return [head, ...rest.sort((a, b) => (normalise(a) < normalise(b) ? -1 : 1))].join("\n");
};
const inShort = (said) => `  (in short) ${String(said).split("\n").join("\n  ")}`;
/** A page in short: its title and its first heading. */
export const titled = (html) => {
  const words = (tag) => (new RegExp(`<${tag}[^>]*>([\\s\\S]*?)</${tag}>`, "i").exec(html)?.[1] ?? "none").replace(/<[^>]+>/g, "").replace(/\s+/g, " ").trim();
  return `a page titled "${words("title")}", its heading "${words("h1")}"`;
};
/** The headers of a request that matter to send it again; a secret is written as whose it is. */
function shownHeaders(headers, who) {
  return Object.entries(headers)
    .filter(([k]) => !/^content-length$/i.test(k))
    .map(([k, v]) => {
      if (/^authorization$/i.test(k)) return [k, `${String(v).split(" ")[0]} <the token of ${who ?? "someone"}>`];
      if (/^cookie$/i.test(k)) return [k, String(v).replace(/=[^;]*/g, "=<value>")];
      return [k, v];
    })
    .map(([k, v]) => `>   ${k}: ${v}`);
}
/**
 * One request over HTTP (never through the sandbox's proxy). `to` is where it goes (`127.0.0.1:8080`), `host` the
 * name asked for, `from` the address of this machine it comes from. `short` says a long body in a few words of its own.
 */
export function ask(url, { method = "GET", headers = {}, body, host, to, from, tls, who, short, what, max = 8000, timeout = 40_000 } = {}) {
  const at = new URL(url);
  const named = host ?? at.host;
  const target = to ?? at.host;
  const secure = at.protocol === "https:" || tls;
  const [hostname, port] = [target.replace(/:\d+$/, ""), Number(/:(\d+)$/.exec(target)?.[1] ?? (secure ? 443 : 80))];
  const options = { hostname, port, path: at.pathname + at.search, method, headers: { host: named, ...headers }, agent: false, timeout: timeout * PATIENCE, ...(from ? { localAddress: from, family: from.includes(":") ? 6 : 4 } : {}) };
  if (secure) Object.assign(options, { servername: named.replace(/:\d+$/, ""), ...(tls ?? {}) });
  const asked = [
    `> ${method} ${secure ? "https" : "http"}://${named}${at.pathname}${at.search}`,
    ...(target === named ? [] : [`>   (to ${target}${from ? `, from ${from}` : ""})`]),
    ...(who ? [`>   (as ${who})`] : []),
    ...shownHeaders(headers, who),
  ];
  if (body !== undefined && String(body) !== "") {
    const text = String(body);
    asked.push(">", !printable(text) || text.length > 4000 ? `> (${what ?? "a body"}, ${Buffer.byteLength(body)} bytes)` : text.split("\n").map((line) => `> ${line}`).join("\n"));
  }
  return new Promise((yes, no) => {
    const started = Date.now();
    const sent = (secure ? https : http).request(options, (res) => {
      const chunks = [];
      let first;
      res.on("data", (chunk) => {
        first ??= Date.now() - started;
        chunks.push(chunk);
      });
      res.on("error", no);
      res.on("end", () => {
        const bytes = Buffer.concat(chunks);
        const answer = {
          status: res.statusCode,
          headers: res.headers,
          rawHeaders: res.rawHeaders,
          bytes,
          text: bytes.toString("utf8"),
          first,
          took: Date.now() - started,
          chunks: chunks.length,
          cert: secure ? res.socket.getPeerCertificate?.() : undefined,
          json() {
            return JSON.parse(this.text);
          },
        };
        // A page of the dashboard's names files whose names change with every build of it.
        if (/\/_next\/static\//.test(answer.text)) short ??= titled;
        const heads = Object.entries(res.headers)
          .filter(([k]) => !HIDDEN.has(k))
          .sort()
          .map(([k, v]) => `<   ${k}: ${Array.isArray(v) ? v.join(" ;; ") : v}`);
        const back = !bytes.length ? [] : short ? [inShort(short(answer.text, answer))] : !printable(answer.text) ? [`  (${bytes.length} bytes)`] : [shownBody(answer.text, max)];
        write([...asked, `< ${res.statusCode}`, ...heads, ...back].join("\n"));
        yes(answer);
      });
    });
    sent.on("timeout", () => sent.destroy(new Failed(`${method} ${url} took longer than ${timeout * PATIENCE} ms`)));
    sent.on("error", no);
    if (body !== undefined) sent.write(body);
    sent.end();
  });
}
/** A visitor's request through srv_a's router. */
export const visit = (host, at = "/", options = {}) => ask(`http://${host}${at}`, { to: "127.0.0.1:8080", ...options });
/**
 * Areas run side by side in the operator's team: a project there is the area's that makes it first, and another that makes
 * one of its name is told whose it is. `cargo xtask check` finds those it can read (`xtask/src/walk_areas_projects.rs`).
 * A link is there with what it says at once, so of two areas at one moment one is the first.
 */
export function makes(project, token, base = CP) {
  if (base !== CP || token !== operator() || !/^[a-z0-9-]+$/.test(project ?? "")) return;
  const [mine, by] = [path.basename(process.argv[1]), `${SCRATCH}/project-${project}`];
  try {
    fs.symlinkSync(mine, by);
  } catch (error) {
    if (error.code !== "EEXIST") throw error;
  }
  const first = fs.readlinkSync(by);
  if (first !== mine) throw new Failed(`a project called ${project} is another area's: ${first} makes it, and so does ${mine}`);
}
/** A call to the API: `token` (the operator's unless given; null for none), `body` as JSON. */
export function api(method, at, { token = operator(), who = token === null ? "nobody" : "the operator", body, headers = {}, base = CP, ...rest } = {}) {
  if (method === "POST" && at === "/v1/projects") makes(body?.name, token, base);
  return ask(`${base}${at}`, {
    method,
    who,
    headers: {
      ...(token ? { authorization: `Bearer ${token}` } : {}),
      ...(body === undefined ? {} : { "content-type": "application/json" }),
      ...headers,
    },
    ...(body === undefined ? {} : { body: typeof body === "string" ? body : JSON.stringify(body) }),
    ...rest,
  });
}

/** An argument as it is typed in a shell, on one line. */
export const typed = (arg) => {
  if (/^[\w@%+=:,./-]+$/.test(arg)) return arg;
  if (/[\n\t']/.test(arg)) return `$'${arg.replaceAll("\\", "\\\\").replaceAll("'", "\\'").replaceAll("\n", "\\n").replaceAll("\t", "\\t")}'`;
  return `'${arg}'`;
};
/**
 * Runs a program to its end; writes down the command, what it printed and its exit code. `beside` is what else it
 * needs, a line each; `short` says what it printed in a few words of its own, where that is long. One still running after
 * `timeout` is killed, and its exit line and `all` say so.
 */
export function run(command, args, { env = {}, cwd = SCRATCH, stdin, shown, beside = [], timeout = 120_000, short, max = 12_000 } = {}) {
  return new Promise((yes) => {
    // PWD as a shell would have it: a program may believe it over the folder it runs in.
    const child = spawn(command, args, { cwd, env: { ...process.env, PWD: cwd, ...env }, stdio: [stdin === undefined ? "ignore" : "pipe", "pipe", "pipe"] });
    let [out, err] = ["", ""];
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (err += d));
    if (stdin !== undefined) {
      child.stdin.on("error", () => {});
      child.stdin.end(stdin);
    }
    timeout *= PATIENCE;
    let killed = false;
    const timer = setTimeout(() => (killed = child.kill("SIGKILL")), timeout);
    child.on("error", (error) => {
      clearTimeout(timer);
      yes({ code: -1, out, err: String(error), all: String(error) });
    });
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      // One that had ended by itself as its limit came has its own code.
      const why = killed && signal === "SIGKILL" ? `its limit of ${timeout / 1000} s ended it` : "";
      const said = short && code === 0 ? [inShort(short(out))] : [out, err].filter((text) => text.trim()).map((text) => shownBody(text, max));
      write([
        `$ ${shown ?? [command, ...args].map(typed).join(" ")}`,
        ...(cwd === SCRATCH ? [] : [`$   (in ${cwd})`]),
        ...beside.map((line) => `$   (${line})`),
        ...said,
        `  = ${code ?? signal}${why && ` (${why})`}`,
      ].join("\n"));
      yes({ code, signal, out, err, all: `${why && `${why}: `}${out}${err}`, json: () => JSON.parse(out) });
    });
  });
}
/** A `weft` command. `as` names who runs it in the transcript, `token` is theirs (the operator's unless given). */
export async function weft(args, { token = operator(), as = "the operator", code, env = {}, api: base = CP, ...rest } = {}) {
  const list = typeof args === "string" ? args.split(" ") : args;
  const create = list.findIndex((word, i) => word === "projects" && list[i + 1] === "create");
  if (create >= 0) makes(list[create + 2], token, base);
  const vars = { WEFT_API_URL: base, WEFT_CONFIG_DIR: `${SCRATCH}/no-config`, ...env };
  if (token) vars.WEFT_TOKEN = token;
  const beside = [
    ...(as === "the operator" ? [] : [`as ${as}`]),
    ...(base === CP ? [] : [`WEFT_API_URL=${base}`]),
    ...Object.entries(env).filter(([k]) => k !== "WEFT_CONFIG_DIR").map(([k, v]) => `${k}=${v}`),
    ...(rest.stdin === undefined ? [] : [`given ${JSON.stringify(String(rest.stdin).slice(0, 200))} on its input`]),
  ];
  const ran = await run(W, list, { shown: `weft ${list.map(typed).join(" ")}`, beside, env: vars, ...rest });
  if (code !== undefined && ran.code !== code) {
    throw new Failed(`\`weft ${list.slice(0, 4).join(" ")}\` ended ${ran.code ?? ran.signal}, not ${code}: ${ran.all.slice(0, 400)}`);
  }
  return ran;
}
/** A wait of `until` that ran out, told apart from a check that failed. */
export class RanOut extends Failed {}
/**
 * Asks `fn` again until it answers something true, writing nothing down; the time runs out as a failure. In a step it ends
 * with the step's limit at the latest, whatever `fn` is at, so that the step can say what was waited for. One begun after
 * that limit has its own time: it puts back what the step had changed.
 */
export async function until(what, fn, { timeout = 60_000, every = 500 } = {}) {
  timeout *= PATIENCE;
  const [from, its] = [Date.now(), within.getStore()];
  const inStep = its && !its.over && !its.past();
  // Which of the two limits is the first is known here: a clock read later may be late for both.
  const stepIsFirst = inStep && its.by < from + timeout;
  let [last, cut] = [undefined, false];
  const ranOut = (seconds, why = "") => new RanOut(`${what}: not within ${seconds} s${why}${last ? ` (${String(last.message ?? last).slice(0, 300)})` : ""}`);
  const asking = async () => {
    while (!cut) {
      try {
        const held = await quietly(fn);
        if (held) return held;
        last = undefined;
      } catch (error) {
        last = error;
      }
      if (Date.now() > from + timeout && (its?.over || !stepIsFirst)) throw ranOut(timeout / 1000);
      await sleep(every);
    }
  };
  if (!inStep) return asking();
  let end;
  const stepEnds = new Promise((_, no) => {
    end = () => {
      cut = true;
      const waited = Number(((Date.now() - from) / 1000).toFixed(1));
      const over = `when the step's ${its.limit / 1000} s were over`;
      const error = stepIsFirst
        ? ranOut(waited, `, ${over}: give the step more than its waits, or no limit of its own`)
        : ranOut(timeout / 1000, `, and was still asking after ${waited} s, ${over}`);
      its.said ??= error.message;
      no(error);
    };
  });
  its.waits.add(end);
  try {
    return await Promise.race([asking(), stepEnds]);
  } finally {
    its.waits.delete(end);
  }
}
