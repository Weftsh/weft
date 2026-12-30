// What a server or a control plane meets behind a company's proxy: a certificate that only the stack's own authority vouches for.
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import { E, equal, put, quietly, run, SCRATCH } from "./lib.mjs";
import { HERE_TO_IT } from "./machine.mjs";

/** Has `answers` answer behind such a certificate, at `port` of `here`, where a machine reaches this one unless said: its address. */
export async function behindItsOwnCertificate(port, answers, here = HERE_TO_IT) {
  const at = `${SCRATCH}/own-${port}`;
  put(at, { ext: `subjectAltName=IP:${here}\n` });
  const made = await quietly(() => run("sh", ["-ec", `cd ${at}
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout key.pem -out own.csr -subj "/CN=the walk's proxy"
    openssl x509 -req -in own.csr -CA ${E}/ca/ca.pem -CAkey ${E}/ca/ca.key -CAcreateserial -CAserial own.srl -days 2 -extfile ext -out own.pem`]));
  equal(made.code, 0, `making the certificate (${made.all.trim().split("\n").at(-1)})`);
  https.createServer({ key: fs.readFileSync(`${at}/key.pem`), cert: fs.readFileSync(`${at}/own.pem`) }, answers).listen(port, here).unref();
  return `https://${here}:${port}`;
}
/** Hands every call on to `port` of `here`, as such a proxy does once it has read it, and tells `heard` of each. */
export const handsOnTo = (port, heard, here = HERE_TO_IT) => (asked, answer) => {
  heard();
  const to = http.request({ host: here, port, path: asked.url, method: asked.method, headers: asked.headers }, (got) => got.pipe(answer.writeHead(got.statusCode, got.headers)));
  to.on("error", () => answer.destroy());
  answer.on("close", () => to.destroy());
  asked.pipe(to);
};
/** Hands every call on to the control plane at `port`, whose answers then say `there` where they said `here`: what it is on the network of whoever asks. */
export function saysThere(own, port, here, there) {
  http.createServer((asked, answer) => {
    const { "accept-encoding": _, ...headers } = asked.headers;
    const to = http.request({ host: "127.0.0.1", port, path: asked.url, method: asked.method, headers }, async (got) => {
      const bytes = Buffer.concat(await got.toArray());
      const said = /json/.test(got.headers["content-type"] ?? "") ? Buffer.from(bytes.toString().replaceAll(here, there)) : bytes;
      const { "content-length": __, "transfer-encoding": ___, ...rest } = got.headers;
      answer.writeHead(got.statusCode, rest).end(said);
    });
    to.on("error", () => answer.destroy());
    answer.on("close", () => to.destroy());
    asked.pipe(to);
  }).listen(own, "127.0.0.1").unref();
  return `http://127.0.0.1:${own}`;
}
