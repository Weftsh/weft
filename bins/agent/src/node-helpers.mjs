// Vercel's helpers for a Node function (decision 0135), as `@vercel/node` adds them to a handler that takes `(req, res)`:
// `req.query`, `req.cookies` and `req.body`, each read when first asked for, and `res.status`, `res.send`, `res.json`
// and `res.redirect`. A body sent as JSON that is not JSON throws an `ApiError`, which the host answers 400 "Invalid
// JSON", as Vercel does; a body over Vercel's 4.5 MB, or what the project says in its place, is answered 413 before the
// function sees it.
import crypto from 'node:crypto';
import { PassThrough } from 'node:stream';
import { parse as parseForm } from 'node:querystring';

/** Vercel's largest request body for a function, for one whose project says no other. */
const MOST_BODY = 4.5 * 1024 * 1024;

export class ApiError extends Error {
  constructor(statusCode, message) {
    super(message);
    this.statusCode = statusCode;
  }
}

/** Adds Vercel's helpers to a request, whose body is at most `most` bytes, and its response. */
export async function addHelpers(req, res, most = MOST_BODY) {
  lazy(req, 'cookies', () => cookies(req.headers.cookie));
  lazy(req, 'query', () => query(req.url));
  const type = req.headers['content-type'];
  const body = type === undefined ? Buffer.alloc(0) : await readBody(req, most);
  lazy(req, 'body', () => parseBody(body, type));
  res.status = (code) => {
    res.statusCode = code;
    return res;
  };
  res.redirect = (statusOrUrl, url) => redirect(res, statusOrUrl, url);
  res.send = (sent) => send(req, res, sent);
  res.json = (sent) => json(req, res, sent);
}

/** Sets `name` on `object` to what `read` gives the first time it is asked for, or to whatever is set first. */
function lazy(object, name, read) {
  const settled = (value) => Object.defineProperty(object, name, { value, enumerable: true, configurable: true, writable: true });
  Object.defineProperty(object, name, {
    enumerable: true,
    configurable: true,
    get: () => (settled(read()), object[name]),
    set: settled,
  });
}

/** An own property of a plain object, so a name such as `__proto__` is only a name. */
function own(object, name, value) {
  Object.defineProperty(object, name, { value, enumerable: true, configurable: true, writable: true });
}

/** The query, a repeated name giving an array of its values. */
function query(url) {
  const found = {};
  const at = (url ?? '').indexOf('?');
  new URLSearchParams(at < 0 ? '' : url.slice(at)).forEach((value, name) => {
    const had = Object.hasOwn(found, name) ? found[name] : undefined;
    own(found, name, had === undefined ? value : Array.isArray(had) ? [...had, value] : [had, value]);
  });
  return found;
}

/** The cookies a request carries, the first of a repeated name kept, as the `cookie` package reads them. */
function cookies(header) {
  const found = {};
  if (!header) return found;
  for (const pair of (Array.isArray(header) ? header.join(';') : header).split(';')) {
    const at = pair.indexOf('=');
    const name = at < 0 ? '' : pair.slice(0, at).trim();
    if (name === '' || Object.hasOwn(found, name)) continue;
    let value = pair.slice(at + 1).trim();
    if (value.length >= 2 && value.startsWith('"') && value.endsWith('"')) value = value.slice(1, -1);
    own(found, name, decode(value));
  }
  return found;
}

function decode(value) {
  if (!value.includes('%')) return value;
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

/** The media type a Content-Type names, `text/plain` when there is none. */
function mediaType(type) {
  return type ? String(type).split(';')[0].trim().toLowerCase() : 'text/plain';
}

function parseBody(body, type) {
  switch (mediaType(type)) {
    case 'application/json':
      try {
        const text = body.toString();
        return text ? JSON.parse(text) : {};
      } catch {
        throw new ApiError(400, 'Invalid JSON');
      }
    case 'application/octet-stream':
      return body;
    case 'application/x-www-form-urlencoded':
      return parseForm(body.toString());
    case 'text/plain':
      return body.toString();
    default:
      return undefined;
  }
}

/** Reads the whole body, then gives it to the function again as a stream, as Vercel does. */
async function readBody(req, most) {
  const chunks = [];
  let size = 0;
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    for await (const chunk of req) {
      size += chunk.length;
      if (size > most) throw new ApiError(413, 'Request Entity Too Large');
      chunks.push(chunk);
    }
  }
  const body = Buffer.concat(chunks);
  const again = new PassThrough();
  const on = again.on.bind(again);
  const theirs = req.on.bind(req);
  req.read = again.read.bind(again);
  req.on = req.addListener = (event, listener) => (event === 'data' || event === 'end' ? on : theirs)(event, listener);
  again.end(body);
  return body;
}

function redirect(res, statusOrUrl, url) {
  const [status, location] = typeof statusOrUrl === 'string' ? [307, statusOrUrl] : [statusOrUrl, url];
  if (typeof status !== 'number' || typeof location !== 'string') {
    throw new Error(
      "Invalid redirect arguments. Please use a single argument URL, e.g. res.redirect('/destination') or use a " +
        "status code and URL, e.g. res.redirect(307, '/destination').",
    );
  }
  res.writeHead(status, { Location: location }).end();
  return res;
}

function json(req, res, value) {
  if (!res.getHeader('content-type')) res.setHeader('content-type', 'application/json; charset=utf-8');
  return send(req, res, JSON.stringify(value));
}

function send(req, res, body) {
  let chunk = body;
  if (typeof chunk === 'string') {
    if (!res.getHeader('content-type')) res.setHeader('content-type', 'text/html');
  } else if (chunk === null) {
    chunk = '';
  } else if (Buffer.isBuffer(chunk)) {
    if (!res.getHeader('content-type')) res.setHeader('content-type', 'application/octet-stream');
  } else if (['boolean', 'number', 'object'].includes(typeof chunk)) {
    return json(req, res, chunk);
  }
  if (typeof chunk === 'string') {
    const type = res.getHeader('content-type');
    if (typeof type === 'string') res.setHeader('content-type', withCharset(type));
    chunk = Buffer.from(chunk, 'utf8');
  } else if (chunk !== undefined && !Buffer.isBuffer(chunk)) {
    throw new Error('`body` is not a valid string, object, boolean, number, Stream, or Buffer');
  }
  if (chunk !== undefined) {
    res.setHeader('content-length', chunk.length);
    if (!res.getHeader('etag')) res.setHeader('etag', weakTag(chunk));
  }
  if (res.statusCode === 204 || res.statusCode === 304) {
    for (const name of ['Content-Type', 'Content-Length', 'Transfer-Encoding']) res.removeHeader(name);
    chunk = undefined;
  }
  res.end(req.method === 'HEAD' ? undefined : chunk);
  return res;
}

/** `type` with its charset set to UTF-8, its parameters in order, as the `content-type` package writes it. */
function withCharset(type) {
  const [media, ...parameters] = type.split(';');
  const kept = parameters.map((parameter) => parameter.trim()).filter((p) => p && !/^charset=/i.test(p));
  return [media.trim().toLowerCase(), ...[...kept, 'charset=utf-8'].sort()].join('; ');
}

/** A weak ETag of `bytes`, as the `etag` package makes it. */
function weakTag(bytes) {
  if (bytes.length === 0) return 'W/"0-2jmj7l5rSw0yVb/vlWAYkK/YBwk"';
  const hash = crypto.createHash('sha1').update(bytes).digest('base64').substring(0, 27);
  return `W/"${bytes.length.toString(16)}-${hash}"`;
}
