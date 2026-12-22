// Weft's functions (decisions 0023, 0135, 0136): what Vercel's Node launcher does, on this server. Edge functions run
// here too, as web-standard handlers, until workerd runs them (decision 0027). The function host serves them on PORT;
// beside a server made for Vercel, the server host hands them, in that server's own process, each request the router
// names a function for.
// The router sends each request with its original path and names the function in `x-weft-function`. A build output's
// function is loaded once from `<WEFT_FUNCTIONS>/<name>.func`; a function in `api/` (decision 0135) from the file the
// manifest the agent writes names for it, and only from inside the project. Each is called as Vercel calls it: a
// default export with Node's request and response (Vercel's helpers added, as `node-helpers.mjs` says), or
// web-standard handlers, one per method or `fetch`, or an edge function, with a `Request`. A function given a time
// limit (its `maxDuration`, from vercel.json or its own `.vc-config.json`, which the agent writes to
// `function-limits.json` beside this file) is answered 504 once it runs past it, as Vercel's are (decision 0067). One
// whose `supportsCancellation` is set (`function-cancels.json`) stops as soon as its visitor leaves (decision 0023).
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { answerFor, failed, web } from './answering.mjs';
import { addHelpers, ApiError } from './node-helpers.mjs';
import { holdBody } from './request-bodies.mjs';
import { typescriptHooks } from './typescript-hooks.mjs';

const root = path.resolve(process.env.WEFT_FUNCTIONS ?? '.vercel/output/functions');
/** The project's folder, where the host starts, or where the preload found it (decision 0137). */
let project = fs.realpathSync('.');
/** The file of each function in `api/`, by name, once `functions` is given their manifest. */
let api = null;
const helpers = process.env.NODEJS_HELPERS !== '0';
const METHODS = ['GET', 'HEAD', 'OPTIONS', 'POST', 'PUT', 'DELETE', 'PATCH'];
const loaded = new Map();
/** Whether a function a build output gives to Bun runs here: on Bun, or as the Bun beside a host on Node. */
let onBun = typeof globalThis.Bun !== 'undefined';
/** Loads one function at a time, so a `listen` caught while one loads is that one's. */
let loading = Promise.resolve();
/** What the agent wrote of the functions in `file`, beside this one, or `none` where it wrote no such file. */
const told = (file, none) => {
  const at = path.join(path.dirname(fileURLToPath(import.meta.url)), file);
  return fs.existsSync(at) ? JSON.parse(fs.readFileSync(at, 'utf8')) : none;
};
/** Seconds by function name, for each with a time limit. */
const limits = told('function-limits.json', {});
/** The functions the project says to stop as soon as their visitor leaves (`supportsCancellation`). */
const cancelling = told('function-cancels.json', []);
/** Bytes a request to each may carry, for each whose project says so (`maxBodySize`, decision 0233). */
const bodies = told('function-body-limits.json', {});
const waitUntil = (promise) => Promise.resolve(promise).catch((error) => console.error(error));
// `waitUntil` from `@vercel/functions`, which reads it from here.
Object.defineProperty(globalThis, Symbol.for('@vercel/request-context'), {
  configurable: true,
  value: { get: () => ({ waitUntil }) },
});

/** Answers 504 once the function `name` runs past its time limit, if it has one; a response already begun is
 * cut off, as Vercel cuts it. What the function writes afterwards goes nowhere. Says when that is, by
 * `performance.now()`. */
function holdToLimit(name, res) {
  const seconds = Number(limits[name]);
  if (!(seconds > 0)) return undefined;
  const timer = setTimeout(() => {
    console.error(`function ${name} ran past its ${seconds}s time limit (maxDuration)`);
    answerFor(res, 504, `The function ran past its ${seconds}s time limit.\n`);
  }, seconds * 1000);
  res.on('close', () => clearTimeout(timer));
  return performance.now() + seconds * 1000;
}

/** The function named `name`, if it is one of this build's: how to call it. */
function load(name) {
  let found = loaded.get(name);
  if (!found) {
    found = loading = loading.catch(() => undefined).then(() => (api ? fromApi(name) : fromOutput(name)));
    loaded.set(name, found);
    found.then((it) => it || loaded.delete(name), () => undefined);
  }
  return found;
}

/** A function a build output holds, by its `.vc-config.json`. */
async function fromOutput(name) {
  if (typeof name !== 'string' || name.split('/').some((part) => part === '' || part === '.' || part === '..')) {
    return null;
  }
  const dir = path.join(root, `${name}.func`);
  if (!dir.startsWith(root + path.sep) || !fs.existsSync(dir)) return null;
  const config = JSON.parse(fs.readFileSync(path.join(dir, '.vc-config.json'), 'utf8'));
  // Given to Bun, on a host on Node: the Bun beside it runs it (decision 0159), and nothing of it is loaded here.
  if (String(config.runtime ?? '').startsWith('bun') && !onBun) return { bun: true };
  const module = await import(pathToFileURL(path.join(dir, config.handler ?? config.entrypoint ?? 'index.js')).href);
  const handler = module.default ?? module.handler ?? module;
  if (String(config.runtime ?? '').startsWith('edge')) return { web: handler };
  // Vercel's Node launcher: `(req, res)`, with its helpers when the function was built for them.
  if (typeof handler === 'function' && handler.length >= 2) return { node: handler, helpers: config.shouldAddHelpers };
  return { web: handler };
}

/** A function in `api/`, by the file the manifest names for it, never one outside the project; as Vercel takes what
 * it exports, through the `.default`s TypeScript and CommonJS leave, and a server it starts in place of a handler. */
async function fromApi(name) {
  const file = typeof name === 'string' && Object.hasOwn(api, name) ? api[name] : undefined;
  if (typeof file !== 'string') return null;
  let real;
  try {
    real = fs.realpathSync(path.resolve(project, file));
  } catch {
    return null;
  }
  if (!real.startsWith(project + path.sep)) return null;
  let server = null;
  const listen = http.Server.prototype.listen;
  http.Server.prototype.listen = function () {
    server = this;
    return this;
  };
  let module;
  try {
    module = await import(pathToFileURL(real).href);
  } finally {
    http.Server.prototype.listen = listen;
  }
  let handler = module;
  for (let i = 0; i < 5 && handler?.default; i++) handler = handler.default;
  const web = METHODS.some((method) => typeof handler?.[method] === 'function') || typeof handler?.fetch === 'function';
  if (String(module.config?.runtime ?? '').startsWith('edge') || web) return { web: handler };
  if (typeof handler === 'function') return { node: handler, helpers: typeof handler.listen !== 'function' };
  if (server) return { node: (req, res) => server.emit('request', req, res), helpers: false };
  throw new Error(`${file} exports no handler: export default a function of (req, res), or GET, POST, ... or fetch`);
}

/** A web-standard handler (a function, `fetch`, or one export per method, each taking a `Request` and returning a
 * `Response`) answered through Node's response, with the function's `name`, when it `ends`, and `body`, what counts what
 * it is sent. */
async function handled(handler, { req, res, name, ends, body }) {
  const call = typeof handler === 'function' ? handler : handler[req.method] ?? handler.fetch;
  if (typeof call !== 'function') {
    res.writeHead(405).end(`This function does not answer ${req.method}.\n`);
    return;
  }
  // Edge functions take a context beside the request; `waitUntil` lets work outlive the answer.
  const watched = (request, ...given) => call(body.watch(request), ...given);
  await web(watched, { req, res, ends, name: `function ${name}`, cancels: cancelling.includes(name) }, { waitUntil });
}

/** What answers a request the router names a function for: a build output's functions, or, given `manifest`, the
 * functions in `api/` it names a file for, in `from`, the project's folder, when the process has moved elsewhere;
 * `beside`, as the Bun beside a host on Node, which runs those given to Bun. */
export function functions({ manifest = null, from = null, beside = false } = {}) {
  if (from) project = fs.realpathSync(from);
  if (beside) onBun = true;
  if (manifest) {
    api = JSON.parse(fs.readFileSync(manifest, 'utf8'));
    typescriptHooks(path.join(project, 'package.json'));
  }
  return answer;
}

/** Calls the function `x-weft-function` names with the request, as Vercel calls it. */
async function answer(req, res) {
  const name = req.headers['x-weft-function'];
  delete req.headers['x-weft-function'];
  // Node may report a write after the response ended (a function past its limit, still working) as an error
  // event, and one nobody listens for would stop this host and every function in it.
  res.on('error', (error) => console.error(`function ${name}: ${error.message}`));
  const ends = holdToLimit(name, res);
  const body = holdBody(name, req, res, bodies[name], ends);
  try {
    const found = await load(name);
    if (!found) {
      res.statusCode = 404;
      res.end(`No function ${name} in this build.\n`);
    } else if (found.bun) {
      await (await import('./on-bun.mjs')).onBun(name, req, res);
    } else if (found.node) {
      if (found.helpers && helpers) await addHelpers(req, res, bodies[name]);
      await found.node(req, res);
    } else {
      await handled(found.web, { req, res, name, ends, body });
    }
  } catch (error) {
    if (body.refused()) return;
    if (error instanceof ApiError && !res.headersSent) {
      // As Vercel answers a body its helpers could not read: the status and its reason, nothing else.
      [res.statusCode, res.statusMessage] = [error.statusCode, error.message];
      res.end();
      return;
    }
    console.error(`function ${name} failed:`, error);
    failed(res);
  } finally {
    body.done();
  }
}
