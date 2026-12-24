// What visitors may send a project's functions: how much one request carries, what others hold meanwhile, and one that
// never ends, all through the router.
// Covers: bins/router/src/{whole,calls,turns}
// Covers: bins/agent/src/{function-host.mjs,functions.mjs,request-bodies.mjs,call_signing}
// Covers: crates/domain/src/function_limits
import http from "node:http";
import { area, check, commit, deploy, done, equal, hostOf, includes, PATIENCE, push, put, quietly, repo, serves, sleep, step, until, visit, weft, write } from "../lib.mjs";

area("bodies", "What visitors may send a project's functions", { told: true });
const MB = 1024 * 1024;
const chunk = Buffer.alloc(256 * 1024, "x");
const reads = `export async function POST(request) { return new Response("read " + (await request.arrayBuffer()).byteLength + "\\n"); }\n`;
/** Holds what it is sent until it has it all, and says to anyone who asks how much of it has come so far. */
const holds = `import http from "node:http";
let come = 0;
http.createServer((request, response) => {
  if (request.method === "GET") return response.end(String(come));
  come = 0;
  request.on("data", (part) => (come += part.length)).on("end", () => response.end("held " + come + "\\n"));
}).listen(process.env.PORT);
`;
let host, work;
/** A request that says it carries `length` bytes and sends as much of them as it is told to, when it is told to. */
function sending(path, length) {
  let [sent, over] = [0, false];
  const request = http.request({ hostname: "127.0.0.1", port: 8080, path, method: "POST", agent: false, headers: { host, "content-type": "application/octet-stream", "content-length": length } });
  const answered = new Promise((yes) => {
    request.on("response", (res) => {
      let text = "";
      res.on("data", (d) => (text += d)).on("error", () => {}).on("close", () => yes({ status: res.statusCode, text, after: res.headers["retry-after"], whole: res.complete }));
    });
    request.on("error", (error) => yes({ status: `none: ${error.code ?? error.message}` }));
  }).then((answer) => { over = true; return answer; });
  return {
    answered,
    over: () => over,
    /** Sends until `bytes` of it have gone, or it has been answered. */
    async upTo(bytes) {
      while (sent < bytes && !over) {
        const next = chunk.subarray(0, Math.min(chunk.length, bytes - sent));
        sent += next.length;
        if (!request.write(next)) await Promise.race([new Promise((yes) => request.once("drain", yes)), answered]);
      }
      if (sent >= length) request.end();
    },
    leaves: () => request.destroy(),
  };
}
/** All of `bytes` sent at once to `path`; what it was answered, written down. */
async function sends(path, bytes) {
  const one = sending(path, bytes);
  await one.upTo(bytes);
  const answer = await one.answered;
  write(`POST ${path} with ${bytes / MB} MB: ${answer.status}${answer.after ? `, Retry-After ${answer.after}` : ""} ${String(answer.text ?? "").trim()}`);
  return answer;
}
await step("a function that reads its request whole is given what visitors send it, and one that streams it any size", async () => {
  work = await repo("bodies", {
    "package.json": { name: "bodies", private: true },
    "public/index.html": "<h1>bodies</h1>\n",
    "api/large.js": reads,
    "api/holds.js": holds,
    "api/breaks.js": `export function GET() { let n = 0; return new Response(new ReadableStream({ async pull(c) { if (n++) { await new Promise((r) => setTimeout(r, 300)); throw new Error("the second half is lost"); } c.enqueue(new TextEncoder().encode("the first half\\n")); } })); }\nexport const POST = GET;\n`,
    "api/stray.js": `export function GET() { setTimeout(() => Promise.reject(new Error("left behind")), 50); return new Response("answered\\n"); }\n`,
    "api/slow.js": `export async function GET() { await new Promise((r) => setTimeout(r, 1500)); return new Response("slow, and whole\\n"); }\n`,
    "api/stream.js": `export async function POST(request) { let n = 0; for await (const part of request.body) n += part.length; return new Response("streamed " + n + "\\n"); }\n`,
  });
  await weft("projects create bodies --repo acme/bodies", { code: 0 });
  await deploy("bodies");
  host = hostOf((await weft(["--json", "projects", "get", "bodies"], { code: 0 })).json().url);
  await serves(host, "/", (a) => a.status === 200);
  const large = await sends("/api/large", 30 * MB);
  equal([large.status, large.text], [200, `read ${30 * MB}\n`], "30 MB, read whole");
  const streamed = await sends("/api/stream", 150 * MB);
  equal([streamed.status, streamed.text], [200, `streamed ${150 * MB}\n`], "150 MB, taken as a stream");
});
await step("an answer its function breaks off half way is cut off, not hung on to nor ended as a whole one, and costs no other request its own", async () => {
  await quietly(() => serves(host, "/api/slow", (a) => a.status === 200));
  const slow = visit(host, "/api/slow");
  const began = Date.now();
  const broken = sending("/api/breaks", 0);
  await broken.upTo(0);
  const got = await Promise.race([broken.answered, sleep(20_000 * PATIENCE).then(() => ({ status: "nothing in all that time" }))]);
  write(`an answer that breaks off: ${got.status} ${JSON.stringify(got.text)}, ${got.whole ? "ended as if it were whole" : "cut off"}`);
  equal([got.status, got.text, got.whole], [200, "the first half\n", false], "what its visitor has");
  check(Date.now() - began < 15_000 * PATIENCE, "its visitor was kept waiting");
  equal((await visit(host, "/api/stray")).status, 200, "an answer whose function fails after it");
  equal([(await slow).status, (await slow).text], [200, "slow, and whole\n"], "the request beside both");
  equal((await visit(host, "/api/slow")).status, 200, "the functions, after that");
});
await step("one that carries more than its function may be sent is refused, by the memory there is and by the project's word", async () => {
  const most = await sends("/api/large", 120 * MB);
  equal(most.status, 413, "120 MB, which a production of 512 MB has no room for");
  includes(most.text, "112 MB", "what it says");
  put(work, { "api/small.js": reads, "platform.json": { functions: { "api/small.js": { maxBodySize: 2 } } } });
  await commit(work, "A function that is sent little");
  await push(work, "bodies");
  await deploy("bodies");
  await serves(host, "/api/small", (a) => a.status !== 404);
  equal((await sends("/api/small", MB)).status, 200, "1 MB, where the project says 2");
  const said = await sends("/api/small", 3 * MB);
  equal(said.status, 413, "3 MB, where the project says 2");
  includes(said.text, "2 MB", "what it says");
});
await step("while one holds the room another large one is asked to try again, and a small one gets through; one that stalls gives way", async () => {
  const held = sending("/api/holds", 100 * MB);
  let sent = 80 * MB;
  await held.upTo(sent);
  // What has been sent may still be on its way: who holds the room is what has come to the app, and only it knows that.
  const come = () => until(`the app to have ${sent} bytes of the first`, async () => held.over() || Number((await visit(host, "/api/holds")).text) >= sent, { every: 100 });
  try {
    // It keeps up, a byte at a time: it is slow, and has not fallen behind, however long the others take.
    let on = true;
    const trickle = (async () => { while (on) { await held.upTo((sent += 1)); await sleep(250); } })();
    await come();
    const second = await sends("/api/large", 40 * MB);
    const small = await sends("/api/large", 1000);
    on = false;
    await trickle;
    equal([second.status, Number(second.after) > 0], [503, true], "a second large one, and whether it says when to come back");
    equal(small.status, 200, "a small one meanwhile");
    check(!held.over(), "the one that kept up was cut off");
    // Now it sends nothing more, for longer than it may once the last of it has come.
    await come();
    await sleep(6500);
    const third = await sends("/api/large", 40 * MB);
    equal(third.status, 200, "a large one that comes once the first has stalled");
    const gone = await held.answered;
    write(`the one that stalled: ${gone.status} ${String(gone.text ?? "").trim()}`);
    equal(gone.status, 408, "the one that stalled");
  } finally {
    held.leaves();
  }
  equal((await visit(host, "/")).status, 200, "the site, all along");
});
done();
