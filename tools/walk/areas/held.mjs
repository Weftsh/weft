// Connections that outlive the request they began as (a WebSocket, a stream of events), closed when who opened them is
// let in no more; and what one visitor may hold of a server: readers of a log, connections.
// Covers: bins/router/src/{let_in,connections,admitted,signed_pass,watched,whole_log,meter}
// Covers: bins/agent/src/{held,last_words,restarts,whole_log} crates/domain/src/{held,share_links}
// Covers: crates/*/src/{share_links,bypass} bins/control-plane/src/http/{share_links,bypass}
// Covers: crates/contracts/src/whole_log
import FS from "node:fs";
import net from "node:net";
import { address, api, area, check, commit, deploy, done, E, equal, git, hostOf, includes, PATIENCE, push, put, quietly, repo, serves, sleep, step, until, visit, weft, write } from "../lib.mjs";
import { close, github, letIn, person } from "../browser.mjs";

area("held", "Connections held open, and closed when access is taken back");
const app = `
const http = require("http"), crypto = require("crypto");
const accept = (key) => crypto.createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
const server = http.createServer((q, r) => {
  if (q.url === "/events") {
    r.writeHead(200, { "content-type": "text/event-stream" });
    const each = setInterval(() => r.write("data: tick\\n\\n"), 300);
    return r.on("close", () => clearInterval(each));
  }
  if (q.url === "/crash") { r.end("going\\n"); return setTimeout(() => { console.log("last words: the till is on fire"); throw new Error("till on fire"); }, 50); }
  if (q.url === "/chatter") { for (let i = 0; i < 40000; i++) console.log("chatter " + i + " " + "x".repeat(280)); return r.end("said\\n"); }
  r.end("wire v1\\n");
});
server.on("upgrade", (q, socket) => {
  socket.write("HTTP/1.1 101 Switching Protocols\\r\\nUpgrade: websocket\\r\\nConnection: Upgrade\\r\\nSec-WebSocket-Accept: " + accept(q.headers["sec-websocket-key"]) + "\\r\\n\\r\\n");
  const each = setInterval(() => socket.write(Buffer.concat([Buffer.from([0x81, 4]), Buffer.from("tick")])), 300);
  socket.on("close", () => clearInterval(each)).on("error", () => {});
});
server.listen(process.env.PORT);
`;
const P = "wire";
let [host, preview] = [];
/** A request put on a socket of its own and left open: what it was answered, how much came since, and whether it was closed. */
async function open(to, at, headers = {}) {
  const socket = net.connect(8080, "127.0.0.1");
  const one = { socket, said: "", ended: false, at: Date.now() };
  socket.on("data", (d) => ((one.said += d.toString("latin1")), (one.at = Date.now())));
  socket.on("error", () => {});
  socket.on("close", () => (one.ended = true));
  const asks = at === "/live" ? { connection: "Upgrade", upgrade: "websocket", "sec-websocket-key": "d2FsayB0aGUgd2FsayB3cw==", "sec-websocket-version": "13" } : {};
  socket.write(`GET ${at} HTTP/1.1\r\n${Object.entries({ host: to, ...asks, ...headers }).map(([k, v]) => `${k}: ${v}\r\n`).join("")}\r\n`);
  await quietly(() => until(`${at} to begin`, async () => one.said.includes("tick") || one.ended, { timeout: 15_000, every: 50 }));
  one.status = Number(/^HTTP\/1\.1 (\d{3})/.exec(one.said)?.[1]);
  return one;
}
/** Opens a WebSocket and a stream of events at once, as whoever `headers` say. */
const both = async (to, headers) => {
  const pair = [await open(to, "/live", headers), await open(to, "/events", headers)];
  equal(pair.map((one) => one.status), [101, 200], "a WebSocket and a stream of events, opened");
  return pair;
};
const goOn = async (pair, who) => {
  const before = pair.map((one) => one.said.length);
  await sleep(1500); // a while in which they would be closed, were they to be
  await until(`${who}'s to bring more`, async () => pair.every((one, i) => one.ended || one.said.length > before[i]), { timeout: 10_000, every: 100 });
  check(pair.every((one) => !one.ended), `${who}'s were closed`);
  write(`${who}: still open, and still bringing what the app sends`);
};
const cut = async (pair, who) => {
  const from = Date.now();
  await quietly(() => until(`${who}'s connections to be closed`, async () => pair.every((one) => one.ended), { timeout: 20_000, every: 50 }));
  check(Date.now() - from < 15_000 * PATIENCE, `it took ${Date.now() - from} ms`);
  write(`${who}: the WebSocket and the stream of events both closed, within seconds`);
};
const cookies = (answer) => [answer.headers["set-cookie"] ?? []].flat().map((c) => c.split(";")[0]).join("; ");

await step("a share link revoked closes the WebSocket and the stream of events it had open, and nobody else's", async () => {
  const work = await repo(P, { "package.json": { name: P, scripts: { start: "node server.js" } }, "server.js": app });
  await git(work, "checkout", "-q", "-b", "chat");
  put(work, { "note.txt": "chat" });
  await commit(work, "chat");
  await push(work, P, "chat");
  await weft(`projects create ${P} --repo acme/${P}`, { code: 0 });
  await deploy(P);
  const branch = await deploy(P, ["--branch", "chat"]);
  [host, preview] = [await address(P), hostOf(branch.url)];
  await serves(preview, "/", (a) => a.status === 401);
  await weft(`access allow ${P} share-links`, { code: 0 });
  const make = async () => (await weft(`--json share ${P} --branch chat --days 2`, { code: 0 })).json();
  const links = [await make(), await make()];
  const taken = async (link) => {
    const at = new URL(link.url);
    return { cookie: cookies(await until("the link to be taken", async () => { const got = await visit(at.host, at.pathname + at.search); return got.status === 303 && got; })) };
  };
  const [a, b] = [await both(preview, await taken(links[0])), await both(preview, await taken(links[1]))];
  await weft(["share-links", "revoke", P, links[0].id ?? links[0].link?.id], { code: 0 });
  await cut(a, "the revoked link's");
  await goOn(b, "the other link's");
  await weft(`access deny ${P} share-links`, { code: 0 });
  await cut(b, "the other link's, once the project takes no share links");
});
await step("a bypass token revoked closes what it had open", async () => {
  const token = (await weft(`--json bypass create ${P}`, { code: 0 })).json().token;
  const headers = { "x-weft-protection-bypass": token };
  await serves(preview, "/", (a) => a.status === 200, { headers });
  const held = await both(preview, headers);
  await goOn(held, "the token's");
  const list = (await weft(`--json bypass list ${P}`, { code: 0 })).json();
  await weft(["bypass", "revoke", P, (list.tokens ?? list)[0].id], { code: 0 });
  await cut(held, "the token's");
});
await step("a member removed has what they had open closed; the policy changed around a member who stays closes nothing", async () => {
  for (const login of ["hd-goes", "hd-stays"]) await weft(`members add ${login}`, { code: 0 });
  const signed = {};
  for (const login of ["hd-goes", "hd-stays"]) {
    const browser = await person();
    await browser.goto(`http://${preview}:8080/`);
    await github(browser, login);
    await browser.waitForURL(`http://${preview}:8080/`);
    await letIn(browser);
    await until(`${login} to be let in`, async () => (await browser.content()).includes("wire v1"));
    const jar = (await browser.context().cookies(`http://${preview}:8080/`)).map((c) => `${c.name}=${c.value}`).join("; ");
    signed[login] = await both(preview, { cookie: jar });
    await browser.context().close();
  }
  await weft(`access allow ${P} user:hd-somebody`, { code: 0 });
  await goOn(signed["hd-goes"], "both members', the policy changed around them");
  await weft("members remove hd-goes", { code: 0 });
  await cut(signed["hd-goes"], "the member removed's");
  await goOn(signed["hd-stays"], "the other member's");
  await weft("members remove hd-stays", { code: 0 });
  await cut(signed["hd-stays"], "the other's, removed too");
});
await step("production protected closes what strangers had open in it", async () => {
  const held = await both(host, {});
  await weft(`access protect-production ${P} on`, { code: 0 });
  try {
    await cut(held, "a stranger's");
    equal((await visit(host, "/")).status, 401, "production, to a stranger");
  } finally {
    // The steps after this one visit production too.
    await weft(`access protect-production ${P} off`, { code: 0 });
  }
  await serves(host, "/", (a) => a.status === 200);
  await goOn(await both(host, {}), "a stranger's, once production is open again");
});
await step("an app that crashes says why in its logs, and is started again", async () => {
  await visit(host, "/crash");
  const lines = await quietly(() => until("its last words", async () => { const said = (await weft(["logs", P, "--lines", "400"], { code: 0, max: 1e7 })).out; return said.includes("Error: till on fire") && said; }, { timeout: 60_000, every: 1000 }));
  includes(lines, "last words: the till is on fire", "its logs");
  write(lines.split("\n").filter((l) => /till|last words|crash|again/i.test(l)).map((l) => l.replace(/^.*?\d\d:\d\d(:\d\d)?\S*\s+/, "")).join("\n"));
  await serves(host, "/", (a) => a.status === 200, { timeout: 90_000 });
});
await step("eight read a project's whole log at a time; the ninth is asked back in a minute, and gets in once one has gone", async () => {
  await quietly(() => visit(host, "/chatter", { timeout: 60_000 }));
  const link = async () => (await quietly(() => api("GET", `/v1/projects/${P}/logs/whole`))).json();
  await until("the server to keep all it said", async () => {
    const ran = await quietly(() => weft(["logs", P, "--whole"], { env: { WEFT_LINKS_VIA: "http://127.0.0.1:8080" }, max: 1e9 }));
    return ran.code === 0 && ran.out.includes("chatter 39999 ");
  }, { timeout: 90_000, every: 2000 });
  const at = JSON.stringify(await link()).match(/https?:\/\/[^"\\]+\/\.weft\/logs\?grant=[^"\\]+/)?.[0];
  check(at, "no link to the whole log");
  const url = new URL(at);
  const slow = async () => {
    const socket = net.connect(8080, "127.0.0.1");
    let said = "";
    socket.on("error", () => {});
    socket.write(`GET ${url.pathname}${url.search} HTTP/1.1\r\nhost: ${url.host}\r\n\r\n`);
    await new Promise((yes) => socket.once("data", (d) => ((said = d.toString("latin1")), socket.pause(), yes())));
    return { socket, status: Number(/^HTTP\/1\.1 (\d{3})/.exec(said)?.[1]) };
  };
  const readers = [];
  for (let i = 0; i < 8; i++) readers.push(await slow());
  equal(readers.map((r) => r.status), Array(8).fill(200), "eight who read slowly");
  const ninth = await quietly(() => visit(url.host, url.pathname + url.search));
  equal([ninth.status, ninth.headers["retry-after"]], [503, "60"], "the ninth");
  write(`the ninth is told: ${ninth.text}`);
  equal((await visit(host, "/")).status, 200, "the app's own visitors meanwhile");
  readers[0].socket.destroy();
  await until("one place to be given back", async () => (await quietly(() => visit(url.host, url.pathname + url.search, { timeout: 60_000 }))).status === 200, { timeout: 30_000 });
  for (const one of readers) one.socket.destroy();
  write("one gone, the next is answered 200");
}, { timeout: 200_000 });
await step("one address may hold an eighth of the connections a server has room for, and no other visitor is kept out", async () => {
  const pid = FS.readdirSync("/proc").filter((p) => /^\d+$/.test(p)).find((p) => {
    try {
      return /weft-router\0?$/.test(FS.readlinkSync(`/proc/${p}/exe`)) && FS.readFileSync(`/proc/${p}/environ`, "utf8").includes(`WEFT_DATA_DIR=${E}/data-a\0`);
    } catch {
      return false;
    }
  });
  check(pid, "no router of srv_a's");
  const files = Number(/Max open files\s+(\d+)/.exec(FS.readFileSync(`/proc/${pid}/limits`, "utf8"))[1]);
  const most = Math.max(128, Math.floor(files / 8));
  const held = [];
  const one = () => new Promise((yes) => {
    const socket = net.connect({ port: 8080, host: "127.0.0.1", localAddress: "95.217.0.15" });
    socket.closed_ = false;
    socket.on("close", () => (socket.closed_ = true)).on("error", () => {});
    socket.on("data", () => (socket.answered = true));
    socket.once("connect", () => yes(socket));
    setTimeout(() => yes(socket), 5000);
  });
  try {
    while (held.length < most) held.push(...(await Promise.all(Array.from({ length: Math.min(100, most - held.length) }, one))));
    await sleep(1000);
    equal(held.filter((s) => s.closed_).length, 0, "closed of as many as one address may hold");
    const more = await Promise.all(Array.from({ length: 5 }, one));
    held.push(...more);
    await until("the next to be closed", async () => more.every((s) => s.closed_), { timeout: 10_000 });
    write("an address holds an eighth of the files the router may open; its next connections are closed");
    equal((await visit(host, "/")).status, 200, "a visitor from another address, meanwhile");
    held[0].write(`GET / HTTP/1.1\r\nhost: ${host}\r\n\r\n`);
    await until("one it holds to be answered", async () => held[0].answered, { timeout: 10_000 });
    held[1].destroy();
    await until("a new one to be kept, once it has let one go", async () => {
      const again = await one();
      held.push(again);
      await sleep(500);
      return !again.closed_;
    }, { timeout: 10_000 });
  } finally {
    for (const socket of held) socket.destroy();
  }
});
await close();
done();
