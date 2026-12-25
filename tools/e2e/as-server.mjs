// One call to the agent API as a server makes it: with the server's key, and signed (decision 0181), which curl cannot.
//
//   node tools/e2e/as-server.mjs <folder> <METHOD> </path?query> [<body file>]
//
// `<folder>/key` holds the server's key. The key pair that signs is made beside it at the first call, `call-key.pem`, and
// used from then on: the control plane binds the server to the first pair that signs with its install key, so one folder
// is one server whose agent has not called yet. It prints the status, then the body, and ends with 0 for any answer, a
// refusal too; with 1 when none came, and with 2 when it was not asked rightly.
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";
import { linkSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import http from "node:http";
import { join } from "node:path";

const WITHIN_MS = 60_000;
const [folder, verb, path, bodyFile] = process.argv.slice(2);
const method = verb?.toUpperCase(); // As node sends it, so as it is signed.
const base = process.env.WEFT_API_URL || "http://127.0.0.1:4700";

const stop = (code, said) => {
  console.error(said);
  process.exit(code);
};

// Whatever throws before the call is sent, as node does over a path with a space: ending with 1 would say it was sent.
const unasked = (error) => stop(2, `the call cannot be made: ${error.message}`);
process.on("uncaughtException", unasked);

/** What `file` holds, or `undefined` when there is none. */
const held = (file) => {
  try {
    return readFileSync(file);
  } catch (error) {
    if (error.code === "ENOENT") return undefined;
    return stop(2, `${file} cannot be read: ${error.message}`);
  }
};

/** The key pair in `file`, made there first. Of two calls that both find none, the second takes the first one's. */
const pairIn = (file) => {
  if (!held(file)) {
    const mine = `${file}.${process.pid}`;
    const { privateKey } = generateKeyPairSync("ed25519");
    writeFileSync(mine, privateKey.export({ type: "pkcs8", format: "pem" }), { mode: 0o600, flag: "wx" });
    try {
      linkSync(mine, file);
    } catch (error) {
      if (error.code !== "EEXIST") throw error;
    } finally {
      unlinkSync(mine);
    }
  }
  try {
    return createPrivateKey(held(file));
  } catch (error) {
    return stop(2, `${file} holds no key pair: ${error.message}`);
  }
};

if (!folder || !method || !path?.startsWith("/")) {
  stop(2, "node tools/e2e/as-server.mjs <folder> <METHOD> </path?query> [<body file>]");
}
if (!URL.canParse(base) || new URL(base).protocol !== "http:") {
  stop(2, `WEFT_API_URL is the test stack's address, http://<host>:<port>, not ${base}`);
}
const key = held(join(folder, "key"))?.toString().trim();
if (!key || key.includes("\n")) {
  stop(2, `${join(folder, "key")} does not hold one key on one line. Put a server's there, with umask 077: what follows WEFT_AGENT_TOKEN= in
  weft servers install-script <server>, or in the user data of a server in the cloud stand-in:
  curl -H "Authorization: Bearer <the account's token>" http://127.0.0.1:4702/stand-in/servers/<n>/user-data`);
}
const body = bodyFile ? (held(bodyFile) ?? stop(2, `there is no ${bodyFile}`)) : Buffer.alloc(0);

// As `Call::message` and `CallSignature::write` in crates/domain/src/call_key.rs have it. tools/lib/as-server_test.py and
// crates/adapters/crypto/src/call_key.rs hold the two to one signature.
const pair = pairIn(join(folder, "call-key.pem"));
const mine = createPublicKey(pair).export({ type: "spki", format: "der" }).subarray(-32).toString("hex");
const authorization = `Bearer ${key}`;
const at = Date.now();
const digest = createHash("sha256").update(body).digest("hex");
const message = ["weft agent call v1", method, path, at, digest, authorization].join("\n");
const headers = {
  authorization,
  "x-weft-call-key": `ed25519:${mine}`,
  "x-weft-call-signature": `${at}.${sign(null, Buffer.from(message), pair).toString("base64url")}`,
  "content-length": body.length,
  ...(bodyFile && { "content-type": "application/json" }),
};

const silent = (error) => stop(1, `no answer from ${base}: ${error.message || error.code}`);
const { hostname, port } = new URL(base);
// An agent of its own: node's shared one goes through HTTP_PROXY where it is told to. The path goes out as it was signed.
const options = { agent: new http.Agent(), host: hostname.replace(/^\[|\]$/g, ""), port, method, path, headers };
const request = http.request(options, async (answer) => {
  try {
    const said = Buffer.concat(await Array.fromAsync(answer));
    process.stdout.write(Buffer.concat([Buffer.from(`${answer.statusCode}\n`), said, Buffer.from("\n")]));
    clearTimeout(late);
  } catch (error) {
    silent(error);
  }
});
const late = setTimeout(() => request.destroy(new Error(`none in ${WITHIN_MS / 1000} s`)), WITHIN_MS);
request.on("error", silent);
request.end(body);
process.off("uncaughtException", unasked);
