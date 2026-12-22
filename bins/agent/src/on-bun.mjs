// The Bun beside a function host on Node, for the functions a build output gives to Bun (`runtime: "bun1.x"`) when
// others ask for Node (decision 0159): the function host again, started with `bun` once the first of them is asked
// for, serving on a socket in a folder only this app's user can open, and each such request handed to it whole. One
// that stops is started again on the next request.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { pipeline } from 'node:stream';
import { fileURLToPath } from 'node:url';
import { answerFor } from './answering.mjs';

const host = path.join(path.dirname(fileURLToPath(import.meta.url)), 'function-host.mjs');
/** How long Bun has to start serving before a request is answered 502. */
const STARTING_MS = 15_000;
/** What stops the app, after which Bun and its folder go with it. */
const SIGNALS = ['SIGTERM', 'SIGINT', 'SIGHUP'];
/** The running Bun: the socket it serves on, and the promise of it, `starting` until it does. */
let serving = null;

/** Resolves once something listens on `socket`, or rejects once Bun has `stopped` or `STARTING_MS` has passed. */
function listening(socket, stopped) {
  const started = Date.now();
  return new Promise((resolve, reject) => {
    const attempt = () => {
      if (stopped()) return reject(new Error('Bun stopped as it started'));
      if (Date.now() - started > STARTING_MS) return reject(new Error(`Bun did not serve in ${STARTING_MS / 1000}s`));
      const probe = net.connect(socket);
      probe.once('connect', () => probe.end(resolve));
      probe.once('error', () => setTimeout(attempt, 25));
    };
    attempt();
  });
}

/** The socket of a running Bun, which is started if there is none. One on its way out, after an exception nobody caught,
 * took its socket away first (`function-host.mjs`): it only finishes what it has begun. */
function bun() {
  if (serving && (serving.starting || fs.existsSync(serving.socket))) return serving.ready;
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'weft-bun-'));
  const socket = path.join(folder, 'functions.sock');
  const child = spawn('bun', [host], {
    env: { ...process.env, WEFT_BUN_SOCKET: socket },
    stdio: ['ignore', 'inherit', 'inherit'],
  });
  let stopped = false;
  const mine = { socket, starting: true, ready: listening(socket, () => stopped).then(() => socket) };
  serving = mine;
  // A stop sent to the app (`TERM` to its group) would end Node before its `exit` event, leaving the folder behind
  // where nothing removes it with the app's container: Bun is stopped and the folder removed first, then the app
  // ends as it would have, unless the app itself listens for the signal.
  const stop = () => {
    child.kill();
    fs.rmSync(folder, { recursive: true, force: true });
  };
  const signalled = (signal) => {
    stop();
    if (process.listenerCount(signal) === 0) process.exit(128 + os.constants.signals[signal]);
  };
  process.once('exit', stop);
  for (const signal of SIGNALS) process.once(signal, signalled);
  const ended = () => {
    stopped = true;
    if (serving === mine) serving = null;
    process.off('exit', stop);
    for (const signal of SIGNALS) process.off(signal, signalled);
    fs.rmSync(folder, { recursive: true, force: true });
  };
  child.once('exit', ended);
  child.once('error', (error) => {
    console.error(`Bun could not start for the functions given to it: ${error.message}`);
    ended();
  });
  mine.ready.catch(() => child.kill()).finally(() => (mine.starting = false));
  return mine.ready;
}

/** Hands the request for the function `name` to Bun, and Bun's answer back. */
export async function onBun(name, req, res) {
  let socket;
  try {
    socket = await bun();
  } catch (error) {
    console.error(`function ${name}: ${error.message}`);
    res.writeHead(502).end('The function could not start on Bun: its project\'s logs say why.\n');
    return;
  }
  // Left open by Bun after its answer: one closed while the rest of a request is on its way takes an answer that came
  // before it, a refusal say, with it.
  const headers = { ...req.headers, 'x-weft-function': name, connection: 'keep-alive' };
  // On a connection of its own: one kept from the last request may be to a Bun on its way out.
  const asked = { socketPath: socket, agent: false, method: req.method, path: req.url, headers };
  const upstream = http.request(asked, (answer) => {
    // Bun may end before its answer has: what is left of it is cut off, and said, unless its visitor has gone already.
    answer.on('error', (error) => res.destroyed || console.error(`function ${name} on Bun: ${error.message}`));
    for (const own of ['connection', 'keep-alive']) delete answer.headers[own];
    res.writeHead(answer.statusCode ?? 502, answer.statusMessage, answer.headers);
    pipeline(answer, res, () => undefined);
  });
  upstream.on('error', (error) => {
    if (res.destroyed) return;
    console.error(`function ${name} on Bun: ${error.message}`);
    answerFor(res, 502, 'The function stopped before it answered: its project\'s logs say why.\n');
  });
  // Bun is told of a visitor who leaves once it has their request, or once the rest of it can no longer come, and does
  // with the function what a host does (`web`).
  const leave = () => upstream.destroy();
  res.on('close', () => (upstream.writableFinished || !req.complete ? leave() : upstream.on('finish', leave)));
  pipeline(req, upstream, () => undefined);
}
