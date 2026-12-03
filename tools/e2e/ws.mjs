// A WebSocket client, as a browser speaks it (RFC 6455: a checked handshake, masked text frames), through the e2e
// router at 127.0.0.1:8080 to an app by its host name, which a made-up name cannot reach by DNS here.
import net from "node:net";
import crypto from "node:crypto";

const [host, path, ...messages] = process.argv.slice(2);
const key = crypto.randomBytes(16).toString("base64");
const expected = crypto.createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
const socket = net.connect(8080, "127.0.0.1");
const frame = (text) => {
  const body = Buffer.from(text);
  const mask = crypto.randomBytes(4);
  return Buffer.concat([Buffer.from([0x81, 0x80 | body.length]), mask, body.map((b, i) => b ^ mask[i % 4])]);
};
let shaken = false;
let left = [...messages];
setTimeout(() => { console.log("no answer in 5 s"); process.exit(1); }, 5000).unref();
socket.write(`GET ${path} HTTP/1.1\r\nHost: ${host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n\r\n`);
socket.on("data", (data) => {
  if (!shaken) {
    const head = data.toString();
    const accept = /sec-websocket-accept: (\S+)/i.exec(head)?.[1];
    console.log(head.split("\r\n")[0], accept === expected ? "(accept checks out)" : `(accept ${accept} is wrong)`);
    if (accept !== expected) process.exit(1);
    shaken = true;
    socket.write(frame(left.shift()));
    return;
  }
  console.log("heard:", data.subarray(2, 2 + (data[1] & 0x7f)).toString());
  if (left.length) socket.write(frame(left.shift()));
  else { socket.end(Buffer.from([0x88, 0x80, 0, 0, 0, 0])); process.exit(0); }
});
