// Serves the built site (`dist/`) as Caddy does on weft.sh: static files, with `/api/tools/*`
// proxied to weft-control-plane (the same Rust handlers production uses), and the referral short-link
// redirect, the page an unknown address answers, what is never served, every answer's headers and whether it is
// compressed taken from
// `.github/deploy/Caddyfile` (never from a Netlify `_redirects` file).
//
// `WEFT_TOOLS_ORIGIN` (default `http://127.0.0.1:4790`) is the control plane Playwright starts.
//
// `serve(port, { split: true })` sends each page in two pieces for Lighthouse first-paint checks, and `{ root }` serves
// the site built there, as `WEFT_SITE_ROOT` does when this is started and not imported.

import { createServer } from "node:http";
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { readFile, stat } from "node:fs/promises";
import { extname, join, normalize, resolve as absolute } from "node:path";
import { fileURLToPath } from "node:url";
import { constants, createGzip } from "node:zlib";

const ROOT = fileURLToPath(new URL("../dist/", import.meta.url));
const CADDYFILE = fileURLToPath(new URL("../../../.github/deploy/Caddyfile", import.meta.url));
const TOOLS_ORIGIN = (process.env.WEFT_TOOLS_ORIGIN ?? "http://127.0.0.1:4790").replace(/\/$/, "");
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

/**
 * The weft.sh `@referral` rule from the production Caddyfile: path regex, Location template, status.
 * Production must use `redir * /?ref=…` (a bare `redir /?ref=…` is a path matcher and returns empty 200).
 */
export function referralFromCaddy(text = readFileSync(CADDYFILE, "utf8")) {
  const pathMatch = text.match(/@referral\s+path_regexp\s+ref\s+(\S+)/);
  // Require `redir *` so local tests cannot mask the production footgun.
  const redirMatch = text.match(/handle\s+@referral\s*\{[^}]*?\bredir\s+\*\s+(\S+)\s+(\d+)\b/s);
  if (!pathMatch || !redirMatch) {
    throw new Error(`${CADDYFILE}: missing @referral path_regexp and \`redir * <to> <status>\` (decision 0198)`);
  }
  return {
    pattern: new RegExp(pathMatch[1]),
    location: redirMatch[1],
    status: Number(redirMatch[2]),
  };
}

/**
 * What weft.sh answers an address with no page, from the production Caddyfile: the page it rewrites a 404 to, which
 * `file_server` then serves with the 404. As with `redir`, only `rewrite * /…` says it: `rewrite /404.html` alone is a
 * path matcher, and the visitor gets an empty page.
 */
export function notFoundFromCaddy(text = readFileSync(CADDYFILE, "utf8")) {
  const rule = text.match(
    /handle_errors\s*\{\s*@missing\s+expression\s+\{err\.status_code\}\s*==\s*404\s+handle\s+@missing\s*\{[^}]*?\brewrite\s+\*\s+(\S+)[^}]*?\bfile_server\b/,
  );
  if (!rule) throw new Error(`${CADDYFILE}: no \`handle_errors\` that serves \`rewrite * <page>\` for a 404`);
  if (!/@dotfiles\s+path\s+\/\.\*\s+\*\/\.\*\s+respond\s+@dotfiles\s+404\b/.test(text)) {
    throw new Error(`${CADDYFILE}: dotfiles are no longer answered 404`);
  }
  return { page: rule[1], hidden: /\/\./ };
}

/**
 * What weft.sh tells a browser with every answer, from the `header { … }` of its own block in the production Caddyfile.
 * Only `Name value` is read: a line that adds, takes away or sets a default (`+`, `-`, `?`, `>`) is refused, not guessed.
 */
export function headersFromCaddy(text = readFileSync(CADDYFILE, "utf8")) {
  const block = text.match(/^https:\/\/weft\.sh \{\n[\s\S]*?^\}/m)?.[0].match(/^\theader \{\n([\s\S]*?)^\t\}/m)?.[1];
  if (!block) throw new Error(`${CADDYFILE}: weft.sh has no \`header { … }\``);
  return block
    .trim()
    .split("\n")
    .map((line) => {
      const said = line.trim().match(/^([A-Za-z][\w-]*) (?:"([^"]*)"|([^\s"]+))$/);
      if (!said) throw new Error(`${CADDYFILE}: weft.sh's \`header\` has a line this does not read: ${line.trim()}`);
      return [said[1], said[2] ?? said[3]];
    });
}

/** Whether weft.sh compresses what it serves from `file_server`: `encode … gzip` in the production Caddyfile. */
export function compressedByCaddy(text = readFileSync(CADDYFILE, "utf8")) {
  const block = text.match(/^https:\/\/weft\.sh \{\n[\s\S]*?^\}/m)?.[0] ?? "";
  return /^\thandle \{\n(?:\t\t.*\n)*?\t\tencode (?:\S+ )*gzip$/m.test(block);
}

/** What Caddy leaves as it is: fonts are compressed already, and so little of anything gains nothing. */
const COMPRESSED = compressedByCaddy();
const gains = (type, size) => /^(text\/|application\/(json|xml)|image\/svg)/.test(type) && size >= 512;

/** `response` itself, or what compresses all that is written to it on its way there. */
function bodyOf(request, response, type, size) {
  if (!COMPRESSED || !gains(type, size) || !/\bgzip\b/.test(request.headers["accept-encoding"] ?? "")) return response;
  response.setHeader("content-encoding", "gzip");
  response.setHeader("vary", "Accept-Encoding");
  const gzip = createGzip({ flush: constants.Z_SYNC_FLUSH });
  gzip.pipe(response);
  return gzip;
}

const HEADERS = headersFromCaddy();
const REFERRAL = referralFromCaddy();
const NOT_FOUND = notFoundFromCaddy();

async function resolve(root, urlPath) {
  const path = normalize(join(root, decodeURIComponent(urlPath)));
  if (!path.startsWith(root.replace(/\/$/, ""))) return null;
  try {
    const info = await stat(path);
    return info.isDirectory() ? join(path, "index.html") : path;
  } catch {
    return null;
  }
}

async function readBody(request) {
  const chunks = [];
  for await (const chunk of request) chunks.push(chunk);
  return Buffer.concat(chunks);
}

async function proxyTools(request, response, pathname) {
  const body = await readBody(request);
  const headers = {};
  for (const [key, value] of Object.entries(request.headers)) {
    if (value === undefined || key === "host" || key === "connection") continue;
    headers[key] = Array.isArray(value) ? value.join(", ") : value;
  }
  const upstream = await fetch(`${TOOLS_ORIGIN}${pathname}`, {
    method: request.method,
    headers,
    body: body.length > 0 && request.method !== "GET" && request.method !== "HEAD" ? body : undefined,
  });
  const answer = Buffer.from(await upstream.arrayBuffer());
  const out = {};
  upstream.headers.forEach((value, key) => {
    out[key] = value;
  });
  response.writeHead(upstream.status, out);
  response.end(answer);
}

function referralLocation(matched) {
  return REFERRAL.location.replaceAll("{re.ref.1}", matched[1] ?? "");
}

export function serve(port, { split = false, root = ROOT } = {}) {
  const server = createServer(async (request, response) => {
    const url = new URL(request.url ?? "/", "http://site");
    for (const [name, value] of HEADERS) response.setHeader(name, value);
    const referral = REFERRAL.pattern.exec(url.pathname);
    if (referral) {
      response.writeHead(REFERRAL.status, { location: referralLocation(referral) });
      response.end();
      return;
    }
    if (url.pathname.startsWith("/api/tools/")) {
      try {
        await proxyTools(request, response, url.pathname);
      } catch (error) {
        response.writeHead(502, { "content-type": "application/json; charset=utf-8" });
        response.end(JSON.stringify({ error: `tools proxy: ${error}` }));
      }
      return;
    }

    if (NOT_FOUND.hidden.test(url.pathname)) {
      response.writeHead(404);
      response.end();
      return;
    }

    const path = await resolve(root, url.pathname);
    try {
      if (!path) throw new Error("not found");
      const body = await readFile(path);
      const immutable = path.includes(`${join(root, "_astro")}`);
      const type = TYPES[extname(path)] ?? "application/octet-stream";
      const out = bodyOf(request, response, type, body.length);
      response.writeHead(200, {
        "content-type": type,
        "cache-control": immutable ? "public, max-age=31536000, immutable" : "no-cache",
      });
      const at = split && extname(path) === ".html" ? body.indexOf("<main") : -1;
      if (at > 0) {
        out.write(body.subarray(0, at));
        await new Promise((later) => setTimeout(later, 100));
      }
      out.end(at > 0 ? body.subarray(at) : body);
    } catch {
      const body = await readFile(join(root, NOT_FOUND.page));
      const out = bodyOf(request, response, TYPES[".html"], body.length);
      response.writeHead(404, { "content-type": TYPES[".html"] });
      out.end(body);
    }
  });
  return new Promise((done) => server.listen(port, "127.0.0.1", () => done(server)));
}

// Started, not imported: by whatever path, so without its links, as node gives this file's own.
if (existsSync(process.argv[1] ?? "") && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const port = Number(process.env.PORT ?? 4410);
  const root = process.env.WEFT_SITE_ROOT ? absolute(process.env.WEFT_SITE_ROOT) : ROOT;
  await serve(port, { root });
  console.log(`serving ${root === ROOT ? "dist" : root} on http://127.0.0.1:${port} (tools → ${TOOLS_ORIGIN})`);
}
