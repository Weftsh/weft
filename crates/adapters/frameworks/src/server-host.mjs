// Weft's host for a Node or Bun server in Vercel's zero-config shape (decision 0133): an entry such as `index.ts` that
// imports Express, Hono, Fastify, Koa, H3, Elysia or NestJS, or a plain `server.js`, which the agent writes beside the
// build and starts as `node .weft/server-host.mjs <entry>`. The entry is loaded as a module; if it listens, it is
// left to, on `PORT` whatever port it names, and otherwise its default export is served on `PORT`, as Vercel serves
// it: a Node handler (Express), an app with a Node callback (Koa) or a `listen` of its own (Fastify), or a
// web-standard `fetch` (Hono, Elysia, H3 2). On Node, a TypeScript entry and what it imports are compiled with the
// project's own `typescript` when it has one, and otherwise run with Node's type stripping; a relative import with no
// extension, or `.js` for a `.ts` file, finds the file that is there, as a bundler would.
import http from 'node:http';
import net from 'node:net';
import fs from 'node:fs';
import path from 'node:path';
import * as modules from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const entry = path.resolve(process.argv[2] ?? '');
const port = Number(process.env.PORT);
const host = '127.0.0.1';
const typescript = /\.[cm]?tsx?$/;

// The first server the entry starts listens on PORT, whatever port it names: Weft chooses the port, as Vercel does
// (where a server's own `listen(3000)` is never what serves). Any later one keeps what it asked for.
let listened = false;
const listen = http.Server.prototype.listen;
http.Server.prototype.listen = function (...args) {
  if (listened) return listen.apply(this, args);
  listened = true;
  return listen.call(this, port, host, args.find((arg) => typeof arg === 'function'));
};
const bunServe = globalThis.Bun?.serve;
if (bunServe) {
  try {
    Bun.serve = (options) => {
      if (listened) return bunServe(options);
      listened = true;
      return bunServe({ ...options, port, hostname: host });
    };
  } catch {
    // A Bun that keeps `Bun.serve` as it is: a server it starts is found by its port instead.
  }
}

if (!globalThis.Bun && typeof modules.registerHooks === 'function') typescriptHooks();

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
    bunServe({ port, hostname: host, fetch: (request, server) => app.fetch(request, server) }); // On Bun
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

/** Relative imports found as a bundler finds them, and TypeScript compiled by the project's own compiler. */
function typescriptHooks() {
  let compiler;
  try {
    compiler = modules.createRequire(entry)('typescript');
  } catch {
    compiler = null; // Node strips the types itself.
  }
  const tried = (specifier, base) => {
    const bare = specifier.replace(/\.[cm]?js$/, '');
    const names = [specifier, `${bare}.ts`, `${bare}.tsx`, `${bare}.mts`, `${bare}.cts`, `${specifier}.js`, `${specifier}.mjs`];
    for (const index of ['index.ts', 'index.tsx', 'index.js', 'index.mjs']) names.push(`${specifier}/${index}`);
    return names.map((name) => new URL(name, base)).find((url) => fs.statSync(url, { throwIfNoEntry: false })?.isFile());
  };
  modules.registerHooks({
    resolve(specifier, context, next) {
      try {
        return next(specifier, context);
      } catch (error) {
        const relative = specifier.startsWith('./') || specifier.startsWith('../');
        const found = relative && context.parentURL?.startsWith('file:') && tried(specifier, context.parentURL);
        if (!found) throw error;
        return next(found.href, context);
      }
    },
    load(url, context, next) {
      if (!compiler || !url.startsWith('file:') || !typescript.test(url) || url.includes('/node_modules/')) {
        return next(url, context);
      }
      const file = fileURLToPath(url);
      const source = fs.readFileSync(file, 'utf8');
      const commonjs = file.endsWith('.cts') || (!file.endsWith('.mts') && !/^\s*(import|export)\s/m.test(source));
      const { outputText } = compiler.transpileModule(source, {
        fileName: file,
        compilerOptions: {
          module: commonjs ? compiler.ModuleKind.CommonJS : compiler.ModuleKind.ESNext,
          target: compiler.ScriptTarget.ES2022,
          jsx: compiler.JsxEmit.ReactJSX,
          experimentalDecorators: true,
          emitDecoratorMetadata: true,
          esModuleInterop: true,
          sourceMap: false,
        },
      });
      return { format: commonjs ? 'commonjs' : 'module', source: outputText, shortCircuit: true };
    },
  });
}
