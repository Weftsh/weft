// Weft's host for a build's functions (decisions 0023, 0135): serves on PORT what `functions.mjs` runs, a build
// output's functions, or those in `api/` whose manifest `WEFT_API` names. Started by a host on Node to run the functions
// a build output gives to Bun (decision 0159), it serves them on the socket `WEFT_BUN_SOCKET` names instead.
//
// Every function of the project runs in this one process, so what goes wrong in one outside its handler (a callback
// that throws, a promise nobody waits for) is that function's failure alone, as decision 0067 says. Only this host does
// so: beside a server, the process is the project's own, and its rules are the server's.
import { AsyncLocalStorage } from 'node:async_hooks';
import fs from 'node:fs';
import http from 'node:http';
import { failed } from './answering.mjs';
import { functions } from './functions.mjs';

/** How long requests under way have to finish once an exception nobody caught ends this process. */
const LAST_MS = 5_000;
const socket = process.env.WEFT_BUN_SOCKET;
delete process.env.WEFT_BUN_SOCKET;
const answer = functions({ manifest: process.env.WEFT_API, beside: Boolean(socket) });
/** The request a function's code runs for, in its callbacks too. */
const running = new AsyncLocalStorage();
/** Each request not yet answered. `returned` once its function has: what answers it from then on is a callback. */
const unanswered = new Set();
let ending = false;

const server = http.createServer((req, res) => {
  const asked = { name: req.headers['x-weft-function'], res, returned: false };
  unanswered.add(asked);
  res.on('close', () => {
    unanswered.delete(asked);
    asked.res = null;
    if (ending && unanswered.size === 0) process.exit(1);
  });
  void running.run(asked, () => answer(req, res).then(() => (asked.returned = true)));
});

/** Takes no more requests, lets those under way finish, and ends the process, which the agent starts again: after an
 * exception nobody caught, what the functions share may be half changed. */
function end() {
  if (ending) return;
  ending = true;
  server.close();
  if (socket) fs.rmSync(socket, { force: true });
  // Nobody is to send another request on a connection that ends with the process.
  for (const { res } of unanswered) res.shouldKeepAlive = false;
  if (unanswered.size === 0) process.exit(1);
  setTimeout(() => process.exit(1), LAST_MS);
}

/** Whether a function listens for `event` too, through an error reporter's SDK say. Then what follows is its to decide,
 * as it is in a process with no host of Weft's. */
const theirs = (event) => process.listenerCount(event) > 1;

process.on('unhandledRejection', (reason) => {
  if (theirs('unhandledRejection')) return;
  const asked = running.getStore();
  console.error(`function ${asked?.name ?? '(unknown)'}: a promise it did not wait for failed:`, reason);
  if (asked) {
    // Once the function has returned, what would have answered the visitor may be what failed.
    if (asked.returned && asked.res) failed(asked.res);
  } else if ([...unanswered].some((each) => each.returned)) {
    // Bun does not say whose it is, and a visitor may wait for ever on what failed: the host starts again.
    end();
  }
});
const uncaught = (error) => {
  if (theirs('uncaughtException')) return;
  const asked = running.getStore();
  console.error(`function ${asked?.name ?? '(unknown)'}: an exception nobody caught:`, error);
  end();
  if (asked?.res) failed(asked.res);
};
// Sentry reports an exception and ends the process, unless something else listens; this says it is no such thing.
process.on('uncaughtException', Object.assign(uncaught, { _errorHandler: true }));

if (socket) server.listen(socket);
else server.listen(Number(process.env.PORT), '127.0.0.1');
