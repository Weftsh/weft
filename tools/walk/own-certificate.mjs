// What a server meets behind a company's proxy: a certificate that only the stack's own authority vouches for.
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import { E, equal, put, quietly, run, SCRATCH } from "./lib.mjs";
import { HERE_TO_IT } from "./machine.mjs";

/** Has `answers` answer behind such a certificate, at `port` of where a machine reaches this one: its address. */
export async function behindItsOwnCertificate(port, answers) {
  const at = `${SCRATCH}/own-${port}`;
  put(at, { ext: `subjectAltName=IP:${HERE_TO_IT}\n` });
  const made = await quietly(() => run("sh", ["-ec", `cd ${at}
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout key.pem -out own.csr -subj "/CN=the walk's proxy"
    openssl x509 -req -in own.csr -CA ${E}/ca/ca.pem -CAkey ${E}/ca/ca.key -CAcreateserial -CAserial own.srl -days 2 -extfile ext -out own.pem`]));
  equal(made.code, 0, `making the certificate (${made.all.trim().split("\n").at(-1)})`);
  https.createServer({ key: fs.readFileSync(`${at}/key.pem`), cert: fs.readFileSync(`${at}/own.pem`) }, answers).listen(port, HERE_TO_IT).unref();
  return `https://${HERE_TO_IT}:${port}`;
}
/** Hands every call on to `port` there, as such a proxy does once it has read it, and tells `heard` of each. */
export const handsOnTo = (port, heard) => (asked, answer) => {
  heard();
  const to = http.request({ host: HERE_TO_IT, port, path: asked.url, method: asked.method, headers: asked.headers }, (got) => got.pipe(answer.writeHead(got.statusCode, got.headers)));
  to.on("error", () => answer.destroy());
  answer.on("close", () => to.destroy());
  asked.pipe(to);
};
