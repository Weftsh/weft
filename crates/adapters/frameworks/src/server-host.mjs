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
import { Readable } from 'node:stream';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { typescriptHooks } from './typescript-hooks.mjs';

const entry = path.resolve(process.argv[2] ?? '');
const port = Number(process.env.PORT);
const host = '127.0.0.1';
const FUNCTION = 'x-weft-function';
const notFound = () => new Response('Not Found', { status: 404 });

// The first server the entry starts listens on PORT, whatever port it names: Weft chooses the port, as Vercel does
// (where a server's own `listen(3000)` is never what serves). Any later one keeps what it asked for.
let listened = false;
const listen = http.Server.prototype.listen;
http.Server.prototype.listen = function (...args) {
  if (listened) return listen.apply(this, args);
  listened = true;
  if (functions) beside(this);
  return listen.call(this, port, host, args.find((arg) => typeof arg === 'function'));
};
const bunServe = globalThis.Bun?.serve;
if (bunServe) {
  try {
    Bun.serve = (options) => {
      if (listened) return bunServe(options);
      listened = true;
      return besideServer(bunServe(besideOptions({ ...options, port, hostname: host })));
    };
  } catch {
    // A Bun that keeps `Bun.serve` as it is: a server it starts is found by its port instead.
  }
}

typescriptHooks(entry);
const manifest = path.join(path.dirname(fileURLToPath(import.meta.url)), 'api-functions.json');
const functions = fs.existsSync(manifest) ? (await import('./functions.mjs')).functions({ manifest }) : null;

const loaded = await import(pathToFileURL(entry).href);
// What a module that listens does at once has been done by now; a server that waits on something first is not
// served twice, as its port is already taken by the time it listens.
await new Promise((resolve) => setTimeout(resolve, 50));
if (!listened && !(await answering(port))) serve(unwrap(loaded));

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
    besideServer(bunServe(besideOptions({ port, hostname: host, fetch }))); // On Bun
  } else if (app && typeof app.fetch === 'function') {
    http.createServer((req, res) => web(app, req, res)).listen(port, host); // Hono, Elysia, H3 2
  } else if (app && typeof app.handler === 'function' && Array.isArray(app.stack)) {
    const h3 = modules.createRequire(entry)('h3'); // H3 1
    http.createServer(h3.toNodeListener(app)).listen(port, host);
  } else if (typeof app === 'function') {
    http.createServer(app.length >= 2 ? app : (req, res) => web({ fetch: app }, req, res)).listen(port, host);
  } else {
    console.error(
      `${path.basename(entry)} neither listened on PORT nor exported an app to serve: export default the app ` +
        '(an Express, Hono, Fastify, Koa, H3 or Elysia app), or have it listen on process.env.PORT',
    );
    process.exitCode = 1;
  }
}

/** A web-standard `fetch` answered through Node's response. */
async function web(app, req, res) {
  try {
    const body = ['GET', 'HEAD'].includes(req.method) ? undefined : req;
    const proto = req.headers['x-forwarded-proto'] ?? 'http';
    const origin = `${proto}://${req.headers['x-forwarded-host'] ?? req.headers.host ?? 'localhost'}`;
    const request = new Request(new URL(req.url, origin), { method: req.method, headers: req.headers, body, duplex: 'half' });
    const context = { waitUntil: (promise) => Promise.resolve(promise).catch((e) => console.error(e)) };
    const response = await app.fetch(request, process.env, context);
    const headers = {};
    for (const [name, value] of response.headers) if (name !== 'set-cookie') headers[name] = value;
    const cookies = typeof response.headers.getSetCookie === 'function' ? response.headers.getSetCookie() : [];
    if (cookies.length > 0) headers['set-cookie'] = cookies;
    res.writeHead(response.status, headers);
    if (response.body) for await (const chunk of response.body) res.write(chunk);
    res.end();
  } catch (error) {
    console.error(error);
    if (!res.headersSent) res.writeHead(500);
    res.end();
  }
}

/** Sends each request the router names a function for to the functions, and every other to `server`'s own handlers. */
function beside(server) {
  const emit = server.emit;
  server.emit = function (event, req, res) {
    if (event === 'request' && req.headers[FUNCTION] !== undefined) {
      functions(req, res);
      return true;
    }
    return emit.apply(this, arguments);
  };
}

/** `Bun.serve`'s options, with each request the router names a function for handed to the functions: through `fetch`,
 * and through any route of the server's own a function's path could reach, which Bun answers before `fetch`. */
function besideOptions(options) {
  if (!functions || !options || typeof options !== 'object') return options;
  const own = options.routes;
  const beside = ([key, route]) => [key, reaches(key) ? besideRoute(route) : route];
  const routes = own && Object.fromEntries(Object.entries(own).map(beside));
  return { ...options, ...(routes && { routes }), fetch: besideFetch(options.fetch ?? notFound) };
}

/** The server `Bun.serve` made, whose `reload` is given options as `Bun.serve` is: Elysia reloads with its own `fetch`.
 * A reload with no `fetch` keeps the one before, already handing functions on. */
function besideServer(server) {
  if (!functions || typeof server?.reload !== 'function') return server;
  const reload = server.reload;
  server.reload = function (options) {
    if (!options || typeof options !== 'object') return reload.call(this, options);
    const { fetch, ...rest } = besideOptions(options);
    return reload.call(this, options.fetch ? { ...rest, fetch } : rest);
  };
  return server;
}

/** Whether a route of `Bun.serve`'s may answer a path under `/api`: one that starts there, or with a parameter or a
 * `*`. */
function reaches(key) {
  return /^\/(?:api(?:\/|$)|:|\*)/.test(key);
}

/** A route of `Bun.serve`'s (a `Response`, a handler, or either by method) that hands a function's request on. */
function besideRoute(route) {
  if (typeof route === 'function') return besideFetch(route);
  if (route instanceof Response) return besideFetch(() => route.clone());
  if (route && Object.getPrototypeOf(route) === Object.prototype) {
    return Object.fromEntries(Object.entries(route).map(([method, each]) => [method, besideRoute(each)]));
  }
  return route;
}

/** A `fetch`, or a route's handler, that hands each request the router names a function for to the functions. */
function besideFetch(fetch) {
  if (!functions || typeof fetch !== 'function') return fetch;
  return function (request, server) {
    return request.headers.has(FUNCTION) ? toFunctions(request) : fetch.call(this, request, server);
  };
}

/** `request`, answered by the functions through a `node:http` server of theirs on a loopback port of this process:
 * they take Node's request and response. One such server, however often the app reloads. */
let inside;
function toFunctions(request) {
  inside ??= new Promise((resolve) => {
    const theirs = http.createServer(functions);
    listen.call(theirs, 0, host, () => resolve(theirs.address().port));
  });
  return inside.then((at) => through(at, request));
}

/** `request`, sent to the functions' server at `at` with nothing changed, and its answer. */
function through(at, request) {
  return new Promise((resolve, reject) => {
    const url = new URL(request.url);
    const headers = Object.fromEntries(request.headers);
    const sent = http.request({ host, port: at, method: request.method, path: url.pathname + url.search, headers });
    sent.on('error', reject);
    sent.on('response', (res) => {
      const answer = new Headers();
      for (const [name, value] of Object.entries(res.headers)) {
        for (const one of [value].flat()) answer.append(name, one);
      }
      const empty = request.method === 'HEAD' || [204, 304].includes(res.statusCode);
      resolve(new Response(empty ? null : Readable.toWeb(res), { status: res.statusCode, headers: answer }));
    });
    if (request.body) Readable.fromWeb(request.body).pipe(sent);
    else sent.end();
  });
}
