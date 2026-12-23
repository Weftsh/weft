// A caller as slow, as silent or as wordy as it likes: requests put on a connection by hand, piece by piece, to see when
// the control plane answers and when it lets go.
import net from "node:net";
import { PATIENCE, sleep, write } from "./lib.mjs";

/** A connection to the control plane, all it has been told kept in `said` and the moment it ended in `ended`. */
export function connection(port = 4700) {
  const socket = net.connect(port, "127.0.0.1");
  const one = { socket, said: "", began: Date.now(), ended: undefined };
  socket.on("data", (d) => (one.said += d));
  socket.on("error", () => {});
  one.closed = new Promise((yes) => socket.on("close", () => ((one.ended = Date.now()), yes(one))));
  one.status = () => Number(/^HTTP\/1\.1 (\d{3})/.exec(one.said)?.[1]);
  /** How long it was kept, in seconds. */
  one.kept = () => ((one.ended ?? Date.now()) - one.began) / 1000;
  one.body = () => one.said.slice(one.said.indexOf("\r\n\r\n") + 4);
  return one;
}
const head = (method, at, headers) => `${method} ${at} HTTP/1.1\r\n${Object.entries({ host: "127.0.0.1:4700", ...headers }).map(([k, v]) => `${k}: ${v}\r\n`).join("")}\r\n`;
/**
 * What is answered to a request's head and the `sent` first bytes of its body, the rest, up to `length`, never sent: an
 * answer means that nothing waited for it. `token` is whoever's in `who`.
 */
export async function begun(method, at, { headers = {}, token, who = token ? "someone" : "nobody", length, sent = 0, chunked = false, within = 15_000 }) {
  const one = connection();
  const sends = { ...headers, ...(token ? { authorization: `Bearer ${token}` } : {}), ...(chunked ? { "transfer-encoding": "chunked" } : { "content-length": length }) };
  const bytes = "x".repeat(sent);
  one.socket.write(head(method, at, sends) + (chunked && sent ? `${sent.toString(16)}\r\n${bytes}\r\n` : bytes));
  const by = Date.now() + within * PATIENCE;
  while (!one.status() && !one.ended && Date.now() < by) await sleep(20);
  await sleep(50);
  one.socket.destroy();
  write(`(a socket) ${who} begins ${method} ${at} with ${chunked ? `${sent} bytes and no length` : `${sent} of ${length} bytes`}: ${one.status() ? `answered ${one.status()} ${one.body().slice(0, 300)}` : "no answer"}`);
  return { status: one.status(), text: one.body() };
}
/** Sends `bytes` on a connection, `pace` of them a second, until they are all sent or it is let go of. */
export async function trickled(one, bytes, pace) {
  for (let at = 0; at < bytes.length && !one.ended && !one.status(); at += pace / 4) {
    one.socket.write(bytes.subarray(at, at + pace / 4));
    await sleep(250);
  }
}
export { head };
