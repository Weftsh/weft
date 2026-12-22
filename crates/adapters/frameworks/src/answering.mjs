// What Weft's hosts say for a function through Node's response, the same in each: the function host, the functions beside
// a server (`functions.mjs`), and the server host.
import { once } from 'node:events';

/** Each response Weft has answered itself, in place of the function that had it. */
const over = new WeakSet();

/** Answers `req` through `res` with what `call` makes of it, a web-standard handler: given a `Request`, and what else is
 * `given`, it returns a `Response`, whose body is read no faster than the visitor takes it. Once nobody waits for the
 * answer, the visitor gone or Weft having answered itself, the body is cancelled and `request.signal` says so. Throws
 * what the handler, or its body, failed with, for its host to answer. */
export async function web(call, req, res, ...given) {
  // A path, as every browser and the router send: another host's address is nothing this app answers for.
  if (!req.url.startsWith('/')) return answerFor(res, 400, 'This request names no path.\n');
  const gone = new AbortController();
  let request;
  // Nobody may be left before the handler is called, which is called all the same: a webhook's sender need not wait.
  if (res.destroyed || over.has(res)) gone.abort();
  res.on('close', () => {
    if (!res.writableFinished || over.has(res)) gone.abort();
    // Kept until now: Node's `Request` takes its signal with it once nobody holds the request, whoever listens to that.
    request = null;
  });
  try {
    request = asked(req, gone.signal);
    const response = await call(request, ...given);
    const body = response.body ? reading(response.body) : null;
    const cancel = () => Promise.resolve(body?.cancel()).catch(() => undefined);
    if (gone.signal.aborted) return void cancel();
    gone.signal.addEventListener('abort', cancel);
    // The head goes with the first piece, so that a body that fails before it has one can still be answered for.
    let piece = req.method === 'HEAD' ? { done: true } : await body?.read();
    if (gone.signal.aborted) return;
    res.writeHead(response.status, headersOf(response));
    for (; piece && !piece.done; piece = await body.read()) {
      if (!res.write(piece.value)) await once(res, 'drain', { signal: gone.signal });
    }
    res.end();
    if (req.method === 'HEAD') cancel();
  } catch (error) {
    // What stops because its visitor left has not failed.
    if (!gone.signal.aborted || error?.name !== 'AbortError') throw error;
  }
}

/** A `Response`'s headers as Node takes them, each cookie one of its own. */
function headersOf(response) {
  const headers = {};
  for (const [name, value] of response.headers) if (name !== 'set-cookie') headers[name] = value;
  const cookies = typeof response.headers.getSetCookie === 'function' ? response.headers.getSetCookie() : [];
  if (cookies.length > 0) headers['set-cookie'] = cookies;
  return headers;
}

/** What reads `body` piece by piece, and cancels it: a stream's own reader, or, for a polyfill's `Response` whose body is
 * of another kind, its iterator. */
function reading(body) {
  if (typeof body.getReader === 'function') return body.getReader();
  const pieces = body[Symbol.asyncIterator]();
  return { read: () => pieces.next(), cancel: () => pieces.return?.() };
}

/** `req` as a `Request`, for as long as `signal` says somebody waits for its answer. */
function asked(req, signal) {
  const body = ['GET', 'HEAD'].includes(req.method) ? undefined : req;
  // The visitor's own origin, which the router passes on: frameworks check a form's Origin against it.
  const proto = req.headers['x-forwarded-proto'] ?? 'http';
  const host = req.headers['x-forwarded-host'] ?? req.headers.host ?? 'localhost';
  // Joined, never resolved: a path can name a host of its own, and an app builds its links from `request.url`.
  return new Request(`${proto}://${host}${req.url}`, { method: req.method, headers: req.headers, body, duplex: 'half', signal });
}

/** Answers for a function that has not: `status`, and `text` saying why, with no header the function set. An answer it
 * has begun is cut off, so nothing takes it for whole, and one it has ended is left to reach the visitor. What the
 * function writes afterwards goes nowhere. */
export function answerFor(res, status, text) {
  if (!res.writableEnded && res.headersSent) {
    // Once what it wrote has left: closed with nothing sent, the connection reads as one that never took the request.
    setImmediate(() => res.destroy());
  } else if (!res.writableEnded) {
    for (const name of res.getHeaderNames()) res.removeHeader(name);
    res.writeHead(status, { 'content-type': 'text/plain; charset=utf-8' });
    res.end(text);
  }
  silence(res);
}

/** Answers for a function that failed. */
export function failed(res) {
  answerFor(res, 500, 'The function failed: its project\'s logs say why.\n');
}

/** Leaves whoever still holds `res` with a response that takes everything and does nothing. Node throws at a header set
 * on an answer already sent, and a throw in a function's own callback has nobody to catch it: it would end the process,
 * and every function in it. */
function silence(res) {
  over.add(res);
  const done = (args) => {
    const told = args.at(-1);
    if (typeof told === 'function') queueMicrotask(told);
  };
  const itself = (...args) => (done(args), res);
  const taken = (...args) => (done(args), true);
  const nothing = (...args) => done(args);
  Object.assign(res, {
    setHeader: () => res,
    setHeaders: () => res,
    appendHeader: () => res,
    writeHead: () => res,
    write: taken,
    end: itself,
    ...Object.fromEntries(
      ['removeHeader', 'flushHeaders', 'addTrailers', 'writeContinue', 'writeProcessing', 'writeEarlyHints'].map(
        (name) => [name, nothing],
      ),
    ),
  });
}
