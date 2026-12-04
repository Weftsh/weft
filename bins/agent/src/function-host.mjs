// Weft's host for a build's functions (decision 0023): what Vercel's Node launcher does, on this server. Edge
// functions run here too, as web-standard handlers, until workerd runs them (decision 0027).
// The router sends each request with its original path and names the function in `x-weft-function`; the
// function's module is loaded once from `<WEFT_FUNCTIONS>/<name>.func` and its default export called with
// Node's request and response, as Vercel calls it. A function given a time limit (its `maxDuration`, from
// vercel.json or its own `.vc-config.json`, which the agent writes to `function-limits.json` beside this file) is
// answered 504 once it runs past it, as Vercel's are (decision 0067).
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = path.resolve(process.env.WEFT_FUNCTIONS ?? '.vercel/output/functions');
const loaded = new Map();
const limitsFile = path.join(path.dirname(fileURLToPath(import.meta.url)), 'function-limits.json');
/** Seconds by function name; a build from before decision 0067 has no file, and no limits. */
const limits = fs.existsSync(limitsFile) ? JSON.parse(fs.readFileSync(limitsFile, 'utf8')) : {};

/** Answers 504 once the function `name` runs past its time limit, if it has one; a response already begun is
 * cut off, as Vercel cuts it. What the function writes afterwards goes nowhere. */
function holdToLimit(name, res) {
  const seconds = Number(limits[name]);
  if (!(seconds > 0)) return;
  const timer = setTimeout(() => {
    console.error(`function ${name} ran past its ${seconds}s time limit (maxDuration)`);
    if (res.headersSent) {
      res.destroy();
    } else {
      res.writeHead(504, { 'content-type': 'text/plain; charset=utf-8' });
      res.end(`The function ran past its ${seconds}s time limit.\n`);
    }
  }, seconds * 1000);
  res.on('close', () => clearTimeout(timer));
}

/** The function named `name`, if it is one of this build's: its handler, and whether it is an edge function. */
async function load(name) {
  if (loaded.has(name)) return loaded.get(name);
  if (typeof name !== 'string' || name.split('/').some((part) => part === '' || part === '.' || part === '..')) {
    return null;
  }
  const dir = path.join(root, `${name}.func`);
  if (!dir.startsWith(root + path.sep) || !fs.existsSync(dir)) return null;
  const config = JSON.parse(fs.readFileSync(path.join(dir, '.vc-config.json'), 'utf8'));
  const module = await import(pathToFileURL(path.join(dir, config.handler ?? config.entrypoint ?? 'index.js')).href);
  const handler = module.default ?? module.handler ?? module;
  const found = { handler, edge: String(config.runtime ?? '').startsWith('edge') };
  loaded.set(name, found);
  return found;
}

/** A web-standard handler (a function, `fetch`, or one export per method, each taking a `Request` and
 * returning a `Response`) answered through Node's response. */
async function web(handler, req, res) {
  const body = ['GET', 'HEAD'].includes(req.method) ? undefined : req;
  // The visitor's own origin, which the router passes on: frameworks check a form's Origin against it.
  const proto = req.headers['x-forwarded-proto'] ?? 'http';
  const host = req.headers['x-forwarded-host'] ?? req.headers.host ?? 'localhost';
  const url = new URL(req.url, `${proto}://${host}`);
  const request = new Request(url, { method: req.method, headers: req.headers, body, duplex: 'half' });
  const call = typeof handler === 'function' ? handler : handler[req.method] ?? handler.fetch;
  if (typeof call !== 'function') {
    res.writeHead(405).end(`This function does not answer ${req.method}.\n`);
    return;
  }
  // Edge functions take a context beside the request; `waitUntil` lets work outlive the answer.
  const context = { waitUntil: (promise) => Promise.resolve(promise).catch((e) => console.error(e)) };
  const response = await call(request, context);
  const headers = {};
  for (const [name, value] of response.headers) if (name !== 'set-cookie') headers[name] = value;
  const cookies = response.headers.getSetCookie();
  if (cookies.length > 0) headers['set-cookie'] = cookies;
  res.writeHead(response.status, headers);
  if (response.body) for await (const chunk of response.body) res.write(chunk);
  res.end();
}

http
  .createServer(async (req, res) => {
    const name = req.headers['x-weft-function'];
    delete req.headers['x-weft-function'];
    // Node may report a write after the response ended (a function past its limit, still working) as an error
    // event, and one nobody listens for would stop this host and every function in it.
    res.on('error', (error) => console.error(`function ${name}: ${error.message}`));
    holdToLimit(name, res);
    try {
      const found = await load(name);
      if (!found) {
        res.statusCode = 404;
        res.end(`No function ${name} in this build.\n`);
      } else if (!found.edge && typeof found.handler === 'function' && found.handler.length >= 2) {
        // Vercel's Node launcher: `(req, res)`. An edge function's two arguments are a request and a context.
        await found.handler(req, res);
      } else {
        await web(found.handler, req, res);
      }
    } catch (error) {
      console.error(`function ${name} failed:`, error);
      if (!res.headersSent) res.statusCode = 500;
      res.end('The function failed: its project\'s logs say why.\n');
    }
  })
  .listen(Number(process.env.PORT), '127.0.0.1');
