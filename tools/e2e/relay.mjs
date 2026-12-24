#!/usr/bin/env node
// Passes every connection on: `node tools/e2e/relay.mjs <from> <to>`, each a port on 127.0.0.1 or the path of a socket.
// A socket is reached from every network of this machine, so two of these, one on each side, let a server in a network
// of its own (tools/e2e/edge.sh) reach something on this machine's 127.0.0.1, and stopping one cuts that server off
// from it, the connections it holds too. Never for production.

import fs from "node:fs";
import net from "node:net";

const [from, to] = process.argv.slice(2);
if (!to) {
  console.error("usage: node tools/e2e/relay.mjs <port or socket> <port or socket>");
  process.exit(2);
}
const at = (place) => (/^\d+$/.test(place) ? { host: "127.0.0.1", port: Number(place) } : { path: place });
if (at(from).path) fs.rmSync(from, { force: true });
net
  .createServer({ allowHalfOpen: true }, (near) => {
    const far = net.connect({ ...at(to), allowHalfOpen: true });
    near.pipe(far).pipe(near);
    near.on("error", () => far.destroy());
    far.on("error", () => near.destroy());
  })
  .listen(at(from));
