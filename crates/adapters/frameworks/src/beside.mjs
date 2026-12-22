// The functions in `api/` beside a server, in its own process (decisions 0136, 0137): what Weft's server host and the
// preload it puts before a framework's own server share. Each request the router names a function for (its
// `x-weft-function` header, which the router drops from what a visitor sends) goes to the functions, and every other
// to the server's own handlers: a `node:http` server's through its `request` event, `Bun.serve`'s through its `fetch`,
// its routes and its `reload`.
import http from 'node:http';
import { pipeline, Readable } from 'node:stream';

const FUNCTION = 'x-weft-function';
const host = '127.0.0.1';
const notFound = () => new Response('Not Found', { status: 404 });
// `listen` as Node made it, before the server host or the preload takes it over: the functions' own server is theirs.
const listen = http.Server.prototype.listen;

/** How `functions`, a Node handler, is put beside a server: `node` takes a `node:http` server's requests, `options`
 * takes `Bun.serve`'s options, and `served` the server `Bun.serve` made. With no functions, each leaves it as it is. */
export function beside(functions) {
  if (!functions) return { node: () => undefined, options: (options) => options, served: (server) => server };

  /** Sends each request the router names a function for to the functions, and every other to `server`'s own
   * handlers. */
  function node(server) {
    const emit = server.emit;
    server.emit = function (event, req, res) {
      if (event === 'request' && req.headers[FUNCTION] !== undefined) {
        functions(req, res);
        return true;
      }
      return emit.apply(this, arguments);
    };
  }

  /** `Bun.serve`'s options, with each request the router names a function for handed to the functions: through
   * `fetch`, and through any route of the server's own a function's path could reach, which Bun answers before
   * `fetch`. */
  function options(given) {
    if (!given || typeof given !== 'object') return given;
    const own = given.routes;
    const wrap = ([key, route]) => [key, reaches(key) ? besideRoute(route) : route];
    const routes = own && Object.fromEntries(Object.entries(own).map(wrap));
    return { ...given, ...(routes && { routes }), fetch: besideFetch(given.fetch ?? notFound) };
  }

  /** The server `Bun.serve` made, whose `reload` is given options as `Bun.serve` is: Elysia reloads with its own
   * `fetch`. A reload with no `fetch` keeps the one before, already handing functions on. */
  function served(server) {
    if (typeof server?.reload !== 'function') return server;
    const reload = server.reload;
    server.reload = function (given) {
      if (!given || typeof given !== 'object') return reload.call(this, given);
      const { fetch, ...rest } = options(given);
      return reload.call(this, given.fetch ? { ...rest, fetch } : rest);
    };
    return server;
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
    if (typeof fetch !== 'function') return fetch;
    return function (request, server) {
      return request.headers.has(FUNCTION) ? toFunctions(request) : fetch.call(this, request, server);
    };
  }

  /** `request`, answered by the functions through a `node:http` server of theirs on a loopback port of this process:
   * they take Node's request and response. One such server, however often the app reloads. What goes wrong between the
   * two (a visitor who leaves an upload half way, most often) is this request's alone, never the server's. */
  let inside;
  function toFunctions(request) {
    inside ??= new Promise((resolve) => {
      const theirs = http.createServer(functions);
      listen.call(theirs, 0, host, () => resolve(theirs.address().port));
    });
    return inside.then((at) => through(at, request)).catch((error) => {
      if (!request.signal?.aborted) console.error(`function ${request.headers.get(FUNCTION)}: ${error.message}`);
      return new Response('This function is not answering.\n', { status: 502 });
    });
  }

  return { node, options, served };
}

/** Whether a route of `Bun.serve`'s may answer a path under `/api`: one that starts there, or with a parameter or a
 * `*`. */
function reaches(key) {
  return /^\/(?:api(?:\/|$)|:|\*)/.test(key);
}

/** `request`, sent to the functions' server at `at` with nothing changed, and its answer. `pipeline` hands on an end that
 * is not one, a body cut off half way, where `pipe` leaves an error nobody listens for, which would end the process. */
function through(at, request) {
  return new Promise((resolve, reject) => {
    const url = new URL(request.url);
    const headers = Object.fromEntries(request.headers);
    const { method, signal } = request;
    const sent = http.request({ host, port: at, method, path: url.pathname + url.search, headers });
    sent.on('error', reject);
    // A visitor who leaves is said to have, once the function has their request: a webhook's sender need not wait.
    const leave = () => sent.destroy();
    sent.on('finish', () => (signal.aborted ? leave() : signal.addEventListener('abort', leave, { once: true })));
    sent.on('response', (res) => {
      const answer = new Headers();
      for (const [name, value] of Object.entries(res.headers)) {
        for (const one of [value].flat()) answer.append(name, one);
      }
      const empty = request.method === 'HEAD' || [204, 304].includes(res.statusCode);
      // Read as the visitor takes it, by its bytes: some versions count its pieces, thousands of them, instead.
      const strategy = new ByteLengthQueuingStrategy({ highWaterMark: 65536 });
      const body = empty ? null : Readable.toWeb(res, { strategy });
      resolve(new Response(body, { status: res.statusCode, headers: answer }));
    });
    if (request.body) pipeline(Readable.fromWeb(request.body), sent, (error) => error && reject(error));
    else sent.end();
  });
}
