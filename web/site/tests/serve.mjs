// Serves the built site (`dist/`) as the Weft router would: a path that is a directory serves its
// `index.html`, anything else is the file or a 404. For the tests and Lighthouse; `node tests/serve.mjs`.
//
// Also mounts POST /api/tools/vercel-savings with the same handler Vercel Edge runs in production, so the
// Playwright features exercise the keyless tools API against a local process.
//
// `serve(port, { split: true })` sends each page in two pieces, everything before `<main` and then the rest
// a tenth of a second later, as a phone on 4G gets a page larger than TCP's first window and as a busy machine's
// parser can take it. Chrome may paint the first piece alone, and Lighthouse then counts every request that
// ended before the page's content as part of its largest paint (900 ms more on /pricing): the page must paint
// whole whichever way it arrives.

import { createServer } from "node:http";
import { readFile, stat } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = fileURLToPath(new URL("../dist/", import.meta.url));
const HANDLER = fileURLToPath(new URL("../src/tools/vercel-savings/handler.ts", import.meta.url));
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
  ".xml": "application/xml",
  ".txt": "text/plain; charset=utf-8",
  ".md": "text/markdown; charset=utf-8",
  ".json": "application/json; charset=utf-8",
};

/** Lazy-load the TypeScript handler (Node strip-types) once per process. */
let savingsHandler;
async function vercelSavings() {
  if (!savingsHandler) {
    const mod = await import(pathToFileURL(HANDLER).href);
    savingsHandler = mod.handleVercelSavings;
  }
  return savingsHandler;
}

async function resolve(urlPath) {
  const path = normalize(join(ROOT, decodeURIComponent(urlPath)));
  if (!path.startsWith(ROOT.replace(/\/$/, ""))) return null;
  try {
    const info = await stat(path);
    return info.isDirectory() ? join(path, "index.html") : path;
  } catch {
    return null;
  }
}

/** Turn a Node request into a Fetch API Request so the Edge handler can run unchanged. */
function toFetchRequest(request, body) {
  const host = request.headers.host ?? "127.0.0.1";
  const url = new URL(request.url ?? "/", `http://${host}`);
  const headers = new Headers();
  for (const [key, value] of Object.entries(request.headers)) {
    if (value !== undefined) headers.set(key, Array.isArray(value) ? value.join(", ") : value);
  }
  const init = { method: request.method, headers };
  if (body.length > 0 && request.method !== "GET" && request.method !== "HEAD") {
    init.body = body;
  }
  return new Request(url, init);
}

async function readBody(request) {
  const chunks = [];
  for await (const chunk of request) chunks.push(chunk);
  return Buffer.concat(chunks);
}

async function writeFetchResponse(nodeResponse, response) {
  const headers = Object.fromEntries(response.headers.entries());
  const body = Buffer.from(await response.arrayBuffer());
  nodeResponse.writeHead(response.status, headers);
  nodeResponse.end(body);
}

export function serve(port, { split = false } = {}) {
  const server = createServer(async (request, response) => {
    const url = new URL(request.url ?? "/", "http://site");
    if (url.pathname === "/api/tools/vercel-savings") {
      try {
        const body = await readBody(request);
        const handle = await vercelSavings();
        const answer = await handle(toFetchRequest(request, body));
        await writeFetchResponse(response, answer);
      } catch (error) {
        response.writeHead(500, { "content-type": "application/json; charset=utf-8" });
        response.end(JSON.stringify({ error: String(error) }));
      }
      return;
    }

    const path = await resolve(url.pathname);
    try {
      if (!path) throw new Error("not found");
      const body = await readFile(path);
      const immutable = path.includes(`${join(ROOT, "_astro")}`);
      response.writeHead(200, {
        "content-type": TYPES[extname(path)] ?? "application/octet-stream",
        "cache-control": immutable ? "public, max-age=31536000, immutable" : "no-cache",
      });
      const at = split && extname(path) === ".html" ? body.indexOf("<main") : -1;
      if (at > 0) {
        response.write(body.subarray(0, at));
        await new Promise((later) => setTimeout(later, 100));
      }
      response.end(at > 0 ? body.subarray(at) : body);
    } catch {
      response.writeHead(404, { "content-type": "text/plain; charset=utf-8" });
      response.end("Not found.\n");
    }
  });
  return new Promise((done) => server.listen(port, "127.0.0.1", () => done(server)));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const port = Number(process.env.PORT ?? 4410);
  await serve(port);
  console.log(`serving dist on http://127.0.0.1:${port}`);
}
