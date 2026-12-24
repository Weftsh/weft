#!/usr/bin/env node
// Puts a database a trip away, as production's is: `node tools/e2e/far-database.mjs <from> <to> <ms>`, both ports on
// 127.0.0.1. Whatever is sent arrives half of <ms> later, each way, so what waits for an answer waits <ms>, and ten rows
// in one answer wait once: a wire, which holds as much as is put in it. Opening a connection is a trip too.
// A <from> of 0 is a port the system picks: `listening on :<port>` says which.
// tools/e2e/up.sh starts it when WEFT_E2E_DATABASE_DELAY_MS says how far.

import net from "node:net";

const [from, to, delay] = process.argv.slice(2).map(Number);
if (!(from >= 0 && to > 0 && delay >= 0)) {
  console.error("usage: node tools/e2e/far-database.mjs <port> <port> <milliseconds>");
  process.exit(2);
}

/** Hands what `near` says to `far`, in order, `ms` after it was said and never sooner, as a timer alone can be. */
function carry(near, far, ms) {
  const onTheWay = [];
  const arrive = () => {
    while (onTheWay.length && onTheWay[0].at <= performance.now()) onTheWay.shift().then();
    if (onTheWay.length) setTimeout(arrive, Math.ceil(onTheWay[0].at - performance.now()));
  };
  const send = (then) => {
    if (onTheWay.push({ at: performance.now() + ms, then }) === 1) setTimeout(arrive, ms);
  };
  near.on("data", (said) => send(() => far.write(said)));
  near.on("end", () => send(() => far.end()));
}

const relay = net
  .createServer({ allowHalfOpen: true, noDelay: true, pauseOnConnect: true }, (near) => {
    const far = net.connect({ host: "127.0.0.1", port: to, allowHalfOpen: true, noDelay: true });
    setTimeout(() => {
      carry(near, far, Math.floor(delay / 2));
      carry(far, near, Math.ceil(delay / 2));
      near.resume();
    }, delay);
    near.on("error", () => far.destroy());
    far.on("error", () => near.destroy());
  })
  .listen({ host: "127.0.0.1", port: from }, () => {
    console.log(`listening on :${relay.address().port}, ${delay} ms from :${to}`);
  });
