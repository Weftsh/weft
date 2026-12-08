// The functions in `api/` beside a framework's own server (decision 0137): Next.js, Nuxt, Nitro, SvelteKit's and
// Astro's Node servers start with their own commands, not through Weft's server host, so the agent puts this file
// before them, through `NODE_OPTIONS` (`--import`) on Node and `BUN_OPTIONS` (`--preload`) on Bun. The server that
// listens on `PORT` takes the functions beside it, as `beside.mjs` says; any other server, and any process the start
// command runs on the way (npm's own), is left as it is. The functions are loaded on the first request for one, from
// the project's folder, which is where the server starts, so the framework starts as it would without them.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { beside } from './beside.mjs';

const port = Number(process.env.PORT);
const here = path.dirname(fileURLToPath(import.meta.url));
const manifest = path.join(here, 'api-functions.json');
// The project's folder, as the server starts there: `functions.mjs` finds each function from it, and a framework may
// move elsewhere as it starts (a Next.js standalone server does).
const project = process.cwd();

let answer;
/** The functions, loaded once, as the first request for one finds them. */
function functions(req, res) {
  answer ??= import('./functions.mjs').then((loaded) => loaded.functions({ manifest, from: project }));
  answer.then(
    (handle) => handle(req, res),
    (error) => {
      console.error('the functions in api/ could not be loaded:', error);
      if (!res.headersSent) res.writeHead(500, { 'content-type': 'text/plain; charset=utf-8' });
      res.end('The functions in api/ could not be loaded: the project\'s logs say why.\n');
    },
  );
}

const around = Number.isInteger(port) && port > 0 && fs.existsSync(manifest) ? beside(functions) : null;

/** Whether `listen`'s arguments name `PORT`: a port, as a number or a string, or an options object with one. */
function onPort(args) {
  const [first] = args;
  const asked = first && typeof first === 'object' ? first.port : first;
  return asked !== undefined && asked !== null && asked !== '' && Number(asked) === port;
}

if (around) {
  const listen = http.Server.prototype.listen;
  http.Server.prototype.listen = function (...args) {
    if (onPort(args)) around.node(this);
    return listen.apply(this, args);
  };
  const bunServe = globalThis.Bun?.serve;
  if (bunServe) {
    try {
      // Bun serves on `PORT` when its options name no port, as Vercel's Bun does.
      Bun.serve = (options) => {
        const asked = options?.unix ? null : (options?.port ?? port);
        if (asked === null || Number(asked) !== port) return bunServe(options);
        return around.served(bunServe(around.options(options)));
      };
    } catch {
      // A Bun that keeps `Bun.serve` as it is: its `node:http` servers still take the functions.
    }
  }
}
