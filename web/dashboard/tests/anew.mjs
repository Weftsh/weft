// Keeps the control plane of the dashboard's scenarios, and starts it anew whenever it is asked to:
// `node tests/anew.mjs <port> <url> <seconds> <command>...`. The control plane keeps everything in memory, so a new one
// holds nothing, and no scenario meets the servers, projects and accounts of those before it (issue 812).
// playwright.config.ts starts this in the control plane's place, with its settings in the environment, and the fixture
// `anew` (steps/fixtures.ts) asks it on `port` of this machine:
//   POST /  ends the control plane, starts it again, and answers once `url` does, which has `seconds` to. It takes
//           some 25 ms.
//   GET /   answers 200 while the control plane runs.
// Either answers 500 when there is none, with what it printed last. The control plane ends with this program, which
// ends when it is told to or when whoever started it is gone, however that went: its standard input then closes.

import { spawn } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import { connect } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";

/** How much of what it prints is kept, in characters. */
const KEPT = 4_000;

const [port, url = "", seconds, command = "", ...args] = process.argv.slice(2);

/** @typedef {{ kill: () => void, gone: Promise<void>, printed: string, ended?: string }} Started */

/** @returns {Started} */
function start() {
  const child = spawn(command, args, { stdio: ["ignore", "pipe", "pipe"] });
  const { promise: gone, resolve } = Promise.withResolvers();
  /** @type {Started} */
  const one = { kill: () => child.kill("SIGKILL"), gone, printed: "" };
  for (const [from, to] of /** @type {const} */ ([
    [child.stdout, process.stdout],
    [child.stderr, process.stderr],
  ])) {
    from.setEncoding("utf8").on("data", (text) => {
      one.printed = (one.printed + text).slice(-KEPT);
      to.write(text);
    });
  }
  const end = (/** @type {string} */ how) => {
    one.ended ??= how;
    resolve(undefined);
  };
  child.on("error", (why) => end(`did not start (${why.message})`));
  child.on("close", (code, signal) => end(`ended by itself (${signal ?? `exit code ${code}`})`));
  return one;
}

/** @param {Started} one
 * @param {string} how */
const said = (one, how) => `The control plane ${how}. It printed last:\n${one.printed.trim() || "(nothing)"}`;

async function answers() {
  try {
    const response = await fetch(url, { signal: AbortSignal.timeout(1_000) });
    await response.arrayBuffer();
    return true;
  } catch {
    // It does not listen yet.
    return false;
  }
}

/** Whether some program listens at `url`. With the one started here gone it is another's, and would pass for a new one. */
async function taken() {
  const { hostname, port: at } = new URL(url);
  const socket = connect(Number(at), hostname);
  try {
    await once(socket, "connect");
    return true;
  } catch {
    // Nobody listens there.
    return false;
  } finally {
    socket.destroy();
  }
}

/** @type {Started | undefined} */
let running;

/** Starts the control plane anew. @returns {Promise<string | undefined>} what went wrong, if something did */
async function anew() {
  running?.kill();
  await running?.gone;
  if (await taken()) return `${url} is already used, by a program that tests/anew.mjs did not start.`;
  const one = (running = start());
  const late = Date.now() + Number(seconds) * 1000;
  while (one.ended === undefined && Date.now() < late) {
    if (await answers()) return undefined;
    await sleep(5);
  }
  return said(one, one.ended ?? `did not answer at ${url} within ${seconds} seconds`);
}

function stop(code = 0) {
  running?.kill();
  process.exit(code);
}
for (const name of /** @type {const} */ (["SIGINT", "SIGTERM", "SIGHUP"])) process.on(name, () => stop());
process.stdin.on("end", () => stop()).resume();

const wrong = await anew();
if (wrong) {
  console.error(wrong);
  stop(1);
}
createServer(async (request, response) => {
  const why =
    request.method === "POST" ? await anew() : running?.ended === undefined ? undefined : said(running, running.ended);
  response.writeHead(why ? 500 : 200, { "content-type": "text/plain" }).end(why);
})
  .on("error", (why) => {
    console.error(why.message);
    stop(1);
  })
  .listen(Number(port), "127.0.0.1");
