// Weft's host for a Node or Bun server in Vercel's zero-config shape (decision 0133): an entry such as `index.ts` that
// imports Express, Hono, Fastify, Koa, H3, Elysia or NestJS, or a plain `server.js`, which the agent writes beside the
// build and starts as `node .weft/server-host.mjs <entry>`. The entry is loaded as a module; if it listens, it is
// left to, on `PORT` whatever port it names, and otherwise its default export is served on `PORT`, as Vercel serves
// it: a Node handler (Express), an app with a Node callback (Koa) or a `listen` of its own (Fastify), or a
// web-standard `fetch` (Hono, Elysia, H3 2). A TypeScript entry runs as `typescript-hooks.mjs`, beside it, says.
// The project's functions in `api/` run in this process beside it (decision 0136), when the agent wrote their manifest
// beside this file: each request the router names a function for goes to them, and every other to the server.
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import * as modules from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { answerFor, web } from './answering.mjs';
import { beside } from './beside.mjs';
import { typescriptHooks } from './typescript-hooks.mjs';

const entry = path.resolve(process.argv[2] ?? '');
const port = Number(process.env.PORT);
const host = '127.0.0.1';

// The first server the entry starts listens on PORT, whatever port it names: Weft chooses the port, as Vercel does
// (where a server's own `listen(3000)` is never what serves). Any later one keeps what it asked for.
let listened = false;
const listen = http.Server.prototype.listen;
http.Server.prototype.listen = function (...args) {
  if (listened) return listen.apply(this, args);
  listened = true;
  around.node(this);
  return listen.call(this, port, host, args.find((arg) => typeof arg === 'function'));
};
const bunServe = globalThis.Bun?.serve;
if (bunServe) {
  try {
    Bun.serve = (options) => {
      if (listened) return bunServe(options);
      listened = true;
      return around.served(bunServe(around.options({ ...options, port, hostname: host })));
    };
  } catch {
    // A Bun that keeps `Bun.serve` as it is: a server it starts is found by its port instead.
  }
}

// An Oxygen worker (Hydrogen 2, which the agent starts with `--oxygen`) opens its cache with `caches.open`, and Node has
// no `caches`: Vercel's builder rewrites each such call to `undefined`, a storefront with no cache, and here
// `caches.open` answers the same.
const oxygen = process.argv.includes('--oxygen');
if (oxygen) globalThis.caches ??= { open: async () => undefined };
const env = oxygen ? oxygenEnv() : process.env;

typescriptHooks(entry);
const manifest = path.join(path.dirname(fileURLToPath(import.meta.url)), 'api-functions.json');
const functions = fs.existsSync(manifest) ? (await import('./functions.mjs')).functions({ manifest }) : null;
const around = beside(functions);

const loaded = await import(pathToFileURL(entry).href);
// What a module that listens does at once has been done by now; a server that waits on something first is not
// served twice, as its port is already taken by the time it listens. What answers on the port may be another program's,
// often one that holds it for a moment only (`specs/tla/AppPorts.tla`), so the host looks again for a second.
const pause = () => new Promise((resolve) => setTimeout(resolve, 50));
await pause();
let looks = 20;
while (!listened && (await answering(port)) && --looks > 0) await pause();
if (!listened && looks > 0) serve(unwrap(loaded));
// A server the entry started some other way keeps this process going. With nothing left to do, and the port still
// answering, it was never this app's; when nobody answers, the app closed its own server, and ends as it meant to.
if (looks === 0) {
  process.once('beforeExit', async () => {
    if (listened || !(await answering(port))) return;
    console.error(`EADDRINUSE: another program listens on PORT (${port}), so ${path.basename(entry)} is not served`);
    process.exitCode = 1;
  });
}

/**
 * What an Oxygen worker's `fetch` is given as `env`: the app's variables, with the defaults Vercel's builder gives the two
 * that Hydrogen's storefront template will not start without, each said in the log as Vercel says it.
 */
function oxygenEnv() {
  const variables = { ...process.env };
  for (const [name, value] of Object.entries({ SESSION_SECRET: 'foobar', PUBLIC_STORE_DOMAIN: 'mock.shop' })) {
    if (variables[name]) continue;
    variables[name] = value;
    console.warn(`Warning: "${name}" env var not set - using default value "${value}"`);
  }
  return variables;
}

/** The entry's default export, through the `.default`s that TypeScript and CommonJS interop leave. */
function unwrap(value) {
  let current = value;
  for (let i = 0; i < 5 && current && typeof current === 'object' && current.default; i++) current = current.default;
  return current;
}

/** Whether something already listens on `port` here: a server the entry started some other way. */
function answering(at) {
  return new Promise((resolve) => {
    const socket = new net.Socket();
    socket.once('connect', () => (socket.destroy(), resolve(true)));
    socket.once('error', () => resolve(false));
    socket.connect(at, host);
  });
}

/** Serves `app` on `PORT` by its shape, or says why it cannot. */
function serve(app) {
  if (app && typeof app.callback === 'function' && typeof app.use === 'function') {
    http.createServer(app.callback()).listen(port, host); // Koa
  } else if (typeof app === 'function' && typeof app.listen === 'function' && typeof app.use === 'function') {
    http.createServer(app).listen(port, host); // Express, Connect
  } else if (app && typeof app.ready === 'function' && typeof app.listen === 'function' && app.server) {
    app.listen({ port, host }); // Fastify
  } else if (app instanceof http.Server) {
    app.listen(port, host);
  } else if (app && typeof app.fetch === 'function' && bunServe) {
    // Bun's own `node:http` listens through `Bun.serve`, so the functions' server must not be taken for the first.
    listened = true;
    const fetch = (request, server) => app.fetch(request, server);
    around.served(bunServe(around.options({ port, hostname: host, fetch }))); // On Bun
  } else if (app && typeof app.fetch === 'function') {
    http.createServer((req, res) => fetched(app, req, res)).listen(port, host); // Hono, Elysia, H3 2
  } else if (app && typeof app.handler === 'function' && Array.isArray(app.stack)) {
    const h3 = modules.createRequire(entry)('h3'); // H3 1
    http.createServer(h3.toNodeListener(app)).listen(port, host);
  } else if (typeof app === 'function') {
    http.createServer(app.length >= 2 ? app : (req, res) => fetched({ fetch: app }, req, res)).listen(port, host);
  } else {
    console.error(
      `${path.basename(entry)} neither listened on PORT nor exported an app to serve: export default the app ` +
        '(an Express, Hono, Fastify, Koa, H3 or Elysia app), or have it listen on process.env.PORT',
    );
    process.exitCode = 1;
  }
}

/** A web-standard `fetch` answered through Node's response. */
async function fetched(app, req, res) {
  try {
    const context = { waitUntil: (promise) => Promise.resolve(promise).catch((e) => console.error(e)) };
    const name = `${req.method} ${req.url.split('?', 1)[0]}`;
    await web((...given) => app.fetch(...given), { req, res, name }, env, context);
  } catch (error) {
    console.error(error);
    answerFor(res, 500, '');
  }
}
