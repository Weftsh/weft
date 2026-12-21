// Serves the built site (`dist/`) as the Weft router would: a path that is a directory serves its
// `index.html`, anything else is the file or a 404. For the tests and Lighthouse; `node tests/serve.mjs`.
//
// `serve(port, { split: true })` sends each page in two pieces, everything before `<main` and then the rest
// a tenth of a second later, as a phone on 4G gets a page larger than TCP's first window and as a busy machine's
// parser can take it. Chrome may paint the first piece alone, and Lighthouse then counts every request that
// ended before the page's content as part of its largest paint (900 ms more on /pricing): the page must paint
// whole whichever way it arrives.

import { createServer } from "node:http";
import { readFile, stat } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../dist/", import.meta.url));
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
  ".xml": "application/xml",
  ".txt": "text/plain; charset=utf-8",
  ".md": "text/markdown; charset=utf-8",
};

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

export function serve(port, { split = false } = {}) {
  const server = createServer(async (request, response) => {
    const asked = new URL(request.url ?? "/", "http://site");
    // Referral short links (decision 0197): `/r/<code>` → `/?ref=<code>`, as `public/_redirects` does in production.
    const referral = asked.pathname.match(/^\/r\/([a-z0-9]{8,12})\/?$/);
    if (referral) {
      response.writeHead(302, { location: `/?ref=${referral[1]}` });
      response.end();
      return;
    }
    const path = await resolve(asked.pathname);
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
