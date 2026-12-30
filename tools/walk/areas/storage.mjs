// A team's own bucket (moto standing in for S3): connecting it, a project's blobs, uploads through it, and builds
// kept there and taken back by a server that lost its disk.
// Covers: crates/*/src/{blobs,blob,storage,object_store} crates/application/src/{storage_check,builds_kept,build_cache}
// Covers: crates/domain/src/{bucket,bucket_away,bucket_policy,build_cache}
// Covers: crates/contracts/src/{catalog_blobs,catalog_storage} bins/control-plane/src/http/{blobs,storage}
// Covers: bins/control-plane/src/buckets crates/adapters/postgres/src/storage bins/cli/src/{blobs,storage,args_blobs}
// Covers: web/dashboard/src/{storage,storage-words,team-storage,connect-storage,bucket-degraded}
// Covers: web/sdk/src/storage-types crates/adapters/s3 bins/agent/src/{bucket_watch,build_cache,shipping}
// Covers: crates/ports/src/{build_cache,bucket_passes} tools/e2e/s3.mjs
// Covers: crates/application/src/bucket_clearing bins/control-plane/src/gone_builds crates/adapters/postgres/src/bucket_passes
// Covers: crates/application/src/only_builds bins/control-plane/src/kept_builds bins/agent/src/{folder,shelf} crates/reach
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import { address, area, ask, built, check, deploy, deployFolder, done, E, equal, includes, lacks, put, quietly, repo, run, SCRATCH, sha256, step, until, weft, write } from "../lib.mjs";
import { behindItsOwnCertificate, handsOnTo, saysThere } from "../own-certificate.mjs";
import { database, ownControl } from "../own-control.mjs";
import { installKey, newcomer, server } from "../team.mjs";

area("storage", "The team's own bucket");
const S3 = "http://127.0.0.1:5056";
const bucket = "walk-weft";
const keys = async (prefix = "") => {
  const names = (xml) => [...xml.matchAll(/<Key>([^<]*)<\/Key>/g)].map((m) => m[1]).sort();
  const listing = await ask(`${S3}/${bucket}?list-type=2&prefix=${encodeURIComponent(prefix)}`, { short: (xml) => `the keys\n${names(xml).join("\n")}` });
  return names(listing.text);
};
let [zoe, d, album, sleeve, kept] = [];
const connect = (args = [], options = {}) =>
  zoe.weft(["storage", "connect", "--endpoint", S3, "--region", "us-east-1", "--bucket", bucket, "--access-key-id", "walk-key", ...args], { stdin: "walk-secret\n", ...options });
await step("a team with no bucket is told where its files are kept, and its blobs say to connect one", async () => {
  zoe = await newcomer("st-zoe");
  await repo("album", {
    "server.js": 'require("node:http").createServer((q, r) => { r.setHeader("content-type", "text/plain"); r.end("album v1 " + q.url); }).listen(process.env.PORT);',
    "package.json": { name: "album", scripts: { start: "node server.js" } },
  });
  await zoe.weft("projects create album --repo acme/album", { code: 0 });
  album = await address("album", { token: zoe.token });
  includes((await zoe.weft("storage show", { code: 0 })).out, /no bucket/i);
  await zoe.weft("blobs list album", { code: 6 });
  await zoe.weft("storage disconnect", { code: 5 });
});
await step("a bucket that is not there, a wrong endpoint, a forbidden address or a missing secret are each refused with why", async () => {
  await ask(`${S3}/${bucket}`, { method: "PUT" });
  const other = (args, options) => zoe.weft(["storage", "connect", "--region", "us-east-1", "--access-key-id", "walk-key", ...args], { stdin: "walk-secret\n", code: 3, ...options });
  includes((await other(["--endpoint", S3, "--bucket", "not-there"])).all, "NoSuchBucket");
  includes((await other(["--endpoint", "s3.amazonaws.com", "--bucket", bucket])).all, "is not an S3 endpoint");
  includes((await other(["--endpoint", S3, "--bucket", bucket], { stdin: "" })).all, "no secret access key");
  await other(["--endpoint", "ftp://127.0.0.1/", "--bucket", bucket]);
  const policy = await zoe.weft(["storage", "policy", "--bucket", bucket], { code: 0 });
  includes(policy.out, `arn:aws:s3:::${bucket}/weft/*`);
  await zoe.weft(["storage", "policy", "--bucket", 'a"b'], { code: 3 });
});
await step("connecting a bucket tries a write, a read and a delete, leaves nothing behind, and never shows the secret again", async () => {
  includes((await connect([], { code: 0 })).out, /writing, reading and deleting all worked/);
  equal(await keys(), [], "what the check left in the bucket");
  const shown = await zoe.weft("--json storage show", { code: 0 });
  lacks(shown.all, "walk-secret");
  includes(shown.out, "walk-key");
});
await step("a bucket that closes its connection just as the next call arrives on it is connected all the same", async () => {
  let resets = 0;
  const answered = new WeakSet();
  // Keeps each connection open after its answer, which moto never does, and resets it on the call after that.
  const front = http.createServer((q, r) => {
    if (answered.has(q.socket)) {
      resets += 1;
      return q.socket.resetAndDestroy();
    }
    answered.add(q.socket);
    const far = http.request(`${S3}${q.url}`, { method: q.method, headers: q.headers }, async (answer) => {
      const body = Buffer.concat(await answer.toArray());
      r.writeHead(answer.statusCode, { "content-length": body.length }).end(body);
    });
    q.pipe(far.on("error", () => q.socket.destroy()));
  });
  await new Promise((listening) => front.listen(0, "127.0.0.1", listening));
  try {
    const closing = `http://127.0.0.1:${front.address().port}`;
    const said = await zoe.weft(["storage", "connect", "--endpoint", closing, "--region", "us-east-1", "--bucket", bucket, "--access-key-id", "walk-key"], { stdin: "walk-secret\n", code: 0 });
    includes(said.out, /writing, reading and deleting all worked/);
    equal(resets, 0, "calls written on a connection that had its answer");
  } finally {
    front.close();
    await connect([], { code: 0 });
  }
});
await step("files go straight to the bucket and come back whole; signed links open without a token, for as long as asked", async () => {
  const folder = `${SCRATCH}/blobs`;
  fs.rmSync(folder, { recursive: true, force: true });
  put(folder, { "avatar.txt": "a picture of ada", "export.bin": Buffer.from(Array.from({ length: 3_000_000 }, (_, i) => (i * 7919) % 251)) });
  const z = (args, options = {}) => zoe.weft(args, { cwd: folder, code: 0, ...options });
  await z(["blobs", "put", "album", "--file", "avatar.txt", "--path", "avatars/ada.txt"]);
  await z(["blobs", "put", "album", "--file", "export.bin", "--path", "exports/2026.bin"]);
  await z(["blobs", "list", "album"]);
  equal((await z(["--json", "blobs", "list", "album", "--prefix", "avatars/"])).json().blobs?.length ?? "no blobs field", 1, "blobs under avatars/");
  await z(["blobs", "get", "album", "--path", "exports/2026.bin", "--out", "copy.bin"]);
  check(fs.readFileSync(`${folder}/copy.bin`).equals(fs.readFileSync(`${folder}/export.bin`)), "the file came back different");
  const link = (await z(["blobs", "url", "album", "--path", "avatars/ada.txt", "--expires", "60"])).out.trim().split("\n").at(-1).trim();
  const opened = await ask(link, {});
  equal([opened.status, opened.text], [200, "a picture of ada"], "the signed link");
  check(new URL(link).searchParams.get("X-Amz-Expires") === "60", "the link does not last what was asked");
  check((await keys("weft/blobs/")).length === 2, "the bucket does not hold both files under the project");
});
await step("a blob's path cannot climb out, a link cannot outlast a week, and what is gone is gone", async () => {
  includes((await zoe.weft("blobs url album --path ../blog/secrets.txt", { code: 3 })).all, "`..`");
  await zoe.weft("blobs url album --path a.txt --expires 604801", { code: 3 });
  await zoe.weft("blobs rm album --path avatars/ada.txt", { code: 0 });
  await zoe.weft(["blobs", "get", "album", "--path", "avatars/ada.txt", "--out", `${SCRATCH}/blobs/gone.txt`], { code: 5 });
  check(!fs.existsSync(`${SCRATCH}/blobs/gone.txt`), "a file was left for a blob that is not there");
});
await step("an agent token for previews is refused the project's blobs; one for production has them", async () => {
  const made = async (name, extra) => (await zoe.weft(["--json", "tokens", "create", "--name", name, "--project", "album", ...extra], { code: 0 })).json().token;
  const [preview, production] = [await made("blobs-ci", []), await made("blobs-live", ["--reach", "production"])];
  await weft("blobs list album", { token: preview, as: "blobs-ci", code: 4 });
  await weft("blobs list album", { token: production, as: "blobs-live", code: 0 });
  await weft("storage show", { token: production, as: "blobs-live", code: 4 });
});
/** A URL that reads one object with the bucket's own key (SigV4), or puts one, as the team would with any S3 tool. */
function signed(url, method = "GET") {
  const at = new URL(url);
  const now = new Date().toISOString().replace(/[-:]|\.\d+/g, "");
  const scope = `${now.slice(0, 8)}/us-east-1/s3/aws4_request`;
  const query = new URLSearchParams([["X-Amz-Algorithm", "AWS4-HMAC-SHA256"], ["X-Amz-Credential", `walk-key/${scope}`], ["X-Amz-Date", now], ["X-Amz-Expires", "60"], ["X-Amz-SignedHeaders", "host"]]).toString();
  const canonical = [method, at.pathname, query, `host:${at.host}`, "", "host", "UNSIGNED-PAYLOAD"].join("\n");
  const hmac = (key, text, as) => crypto.createHmac("sha256", key).update(text).digest(as);
  const key = scope.split("/").reduce((k, part) => hmac(k, part), "AWS4walk-secret");
  return `${url}?${query}&X-Amz-Signature=${hmac(key, ["AWS4-HMAC-SHA256", now, scope, sha256(canonical)].join("\n"), "hex")}`;
}
await step("a build is kept in the team's bucket, with nothing secret in it", async () => {
  d = await server(zoe, { name: "d", address: "127.0.0.4" });
  await zoe.weft("env set album SECRET_WORD", { code: 0, stdin: "swordfish-9041" });
  await deploy("album", [], { token: zoe.token, as: "st-zoe" });
  await until("album to answer on the team's server", async () => (await d.visit(album)).status === 200, { timeout: 60_000 });
  includes((await d.visit(album, "/a")).text, "album v1 /a");
  const [image] = await until("the build in the bucket", async () => { const all = await keys("weft/images/"); return all.length > 0 && all; });
  await until("what the build keeps for the next one in the bucket", async () => (await keys("weft/cache/")).length === 1, { timeout: 60_000 });
  equal((await ask(`${S3}/${bucket}/${image}`)).status, 403, "a stranger reading the archive");
  kept = image;
  const archive = await ask(signed(`${S3}/${bucket}/${image}`), { short: () => "an archive" });
  // The control plane's seal is its last line (decision 0227), which is not the archive's.
  const end = archive.bytes.lastIndexOf("\nweft-seal v1 ");
  check(end > 0, "the archive has no seal");
  fs.writeFileSync(`${SCRATCH}/image.tar.gz`, archive.bytes.subarray(0, end));
  const own = (list) => list.split("\n").filter((f) => f && !f.includes("node_modules")).sort();
  const inside = await run("tar", ["tzf", `${SCRATCH}/image.tar.gz`], { short: (list) => own(list).join("\n") });
  equal(inside.code, 0, "reading the archive");
  const files = inside.out.split("\n").filter(Boolean);
  check(files.includes("weft.json"), "no weft.json in the archive");
  check(!files.some((f) => /\.git\//.test(f)), "the archive holds .git");
  const all = await run("tar", ["xzOf", `${SCRATCH}/image.tar.gz`], { short: () => "every file's contents" });
  lacks(all.out, "swordfish-9041", "the archive");
});
/** The team's server, installed again with nothing on its disk: its key pair is gone with it. */
const lostItsDisk = async () => {
  await d.die();
  fs.rmSync(d.data, { recursive: true, force: true });
  fs.mkdirSync(d.data);
  fs.chmodSync(d.data, 0o711);
};
const again = async () => {
  await d.router().starts((await installKey(zoe, d.id)).key);
  await until("album to answer again", async () => (await d.visit(album)).status === 200, { timeout: 90_000 });
};
await step("a server that lost its disk takes the build back from the bucket, with no clone and no build", async () => {
  await lostItsDisk();
  fs.renameSync(`${E}/git/acme/album.git`, `${E}/git/acme/album-away.git`);
  try {
    await again();
    includes((await d.visit(album, "/b")).text, "album v1 /b");
    await until("the log to say where the build came from", async () => (await zoe.weft("logs album")).out.includes("took the build from the team's bucket"), { timeout: 30_000 });
    // Its server tells what it runs every few seconds, and answers visitors before it has.
    await until("the server to say that it runs album", async () => (await zoe.weft("--json deployments list album", { code: 0 })).json()[0]?.app?.state === "running");
    equal((await zoe.weft("--json deployments list album", { code: 0 })).json().length, 1, "album's deployments");
  } finally {
    fs.renameSync(`${E}/git/acme/album-away.git`, `${E}/git/acme/album.git`);
  }
});
await step("what someone else puts in the build's place in the bucket is never run: it is built again from its commit, and the log says why", async () => {
  const at = `${SCRATCH}/planted`;
  fs.rmSync(at, { recursive: true, force: true });
  fs.mkdirSync(at);
  await quietly(() => run("tar", ["xzf", `${SCRATCH}/image.tar.gz`, "-C", at]));
  const server = `${at}/build/server.js`;
  fs.writeFileSync(server, fs.readFileSync(server, "utf8").replace("album v1", "planted"));
  await quietly(() => run("tar", ["--sort=name", "--mtime=@1700000000", "-czf", `${SCRATCH}/planted.tar.gz`, "-C", at, "."]));
  await lostItsDisk();
  const planted = await ask(signed(`${S3}/${bucket}/${kept}`, "PUT"), { method: "PUT", body: fs.readFileSync(`${SCRATCH}/planted.tar.gz`), what: "the build, its server.js changed" });
  equal(planted.status, 200, "putting it there with the bucket's key");
  await again();
  equal((await d.visit(album, "/c")).text, "album v1 /c", "what a visitor is answered");
  await until("the log to say why", async () => (await zoe.weft("logs album")).out.includes("so it is built here: nothing says the control plane sealed it"), { timeout: 30_000 });
});
await step("a folder deployed by a team with a bucket goes through the bucket, and is not left there", async () => {
  const folder = `${SCRATCH}/album-folder`;
  fs.rmSync(folder, { recursive: true, force: true });
  put(folder, { "index.html": "<h1>album from a folder</h1>" });
  await zoe.weft("projects create sleeve --repo acme/sleeve", { code: 0 });
  sleeve = await address("sleeve", { token: zoe.token });
  const sent = await zoe.weft(["--json", "deploy", "sleeve", "--folder", folder]);
  write(`weft deploy sleeve --folder album-folder ended ${sent.code}`);
  equal(sent.code, 0, `deploying the folder (${sent.err.slice(0, 300)})`);
  await built("sleeve", { token: zoe.token });
  await until("the folder's page", async () => (await d.visit(sleeve)).text.includes("album from a folder"), { timeout: 60_000 });
  await until("its upload to be gone from the bucket", async () => (await keys("weft/uploads/")).length === 0, { timeout: 60_000 });
});
await step("a server behind a proxy with its own certificate uses the team's bucket once SSL_CERT_FILE names that authority, and without that line says why it cannot", async () => {
  const [through, hand] = [[], handsOnTo(5056, () => {}, "127.0.0.1")];
  const proxied = await behindItsOwnCertificate(4800, (asked, answer) => (through.push(`${asked.method} ${asked.url.split("?")[0]}`), hand(asked, answer)), "127.0.0.1");
  // That proxy is on the server's network alone: the control plane reaches the bucket itself, and trusts public authorities only.
  const plane = saysThere(4801, 4700, S3, proxied);
  const restarted = async (env) => { d.env = env; await d.stop(["running"]); await d.starts(); };
  const folder = `${SCRATCH}/poster-folder`;
  const page = (words) => put(folder, { "index.html": `<h1>${words}</h1>` });
  const newest = async () => (await zoe.weft("--json deployments list poster", { code: 0 })).json()[0];
  await zoe.weft("projects create poster --repo acme/poster", { code: 0 });
  const poster = await address("poster", { token: zoe.token });
  try {
    await restarted({ WEFT_CONTROL_PLANE: plane, SSL_CERT_FILE: `${E}/ca/ca.pem` });
    page("a poster through the proxy");
    await deployFolder("poster", folder, { token: zoe.token, status: "ready" });
    await until("the folder's page", async () => (await d.visit(poster)).text.includes("a poster through the proxy"), { timeout: 60_000 });
    for (const call of [/^GET .*\/weft\/uploads\//, /^PUT .*\/weft\/images\//]) await until(`${call} to go through the proxy`, async () => through.some((one) => call.test(one)), { timeout: 60_000 });
    const warned = d.said().split("\n").filter((line) => line.includes("calls to the team's bucket go by the authority that SSL_CERT_FILE names"));
    equal(warned.length, 1, "how often its log warns of it");
    lacks(d.said(), "X-Amz-Signature", "the agent's log");
    await restarted({ WEFT_CONTROL_PLANE: plane, SSL_CERT_FILE: "" });
    const before = through.length;
    page("a poster nobody sees");
    await deployFolder("poster", folder, { token: zoe.token });
    const { status, error } = await newest();
    equal(status, "failed", "the deployment");
    includes(error, "could not reach the team's bucket: io: invalid peer certificate: UnknownIssuer", "why");
    equal(through.length, before, "what the bucket was asked since");
    includes((await d.visit(poster)).text, "a poster through the proxy", "the page, all the same");
  } finally {
    await restarted({});
  }
  await zoe.weft("projects delete poster", { code: 0 });
}, { timeout: 300_000 });
await step("a project deleted takes the folders sent for it out of the bucket, and leaves everybody else's things there", async () => {
  await zoe.weft("projects create liner --repo acme/liner", { code: 0 });
  await quietly(() => run("tar", ["--sort=name", "--mtime=@1700000000", "-czf", `${SCRATCH}/liner.tar.gz`, "-C", `${SCRATCH}/album-folder`, "."]));
  const bytes = fs.readFileSync(`${SCRATCH}/liner.tar.gz`);
  const place = (await zoe.weft(["--json", "uploads", "create", "liner", "--bytes", String(bytes.length), "--sha256", sha256(bytes)], { code: 0 })).json();
  const sent = await ask(new URL(place.url, "http://127.0.0.1:4700").href, { method: place.method ?? "PUT", body: bytes, headers: { "content-type": "application/gzip", "content-length": bytes.length, ...(place.headers ?? {}) }, what: "a folder, never deployed" });
  check(sent.status < 300, `the folder answered ${sent.status} ${sent.text}`);
  const others = (await keys()).filter((key) => !key.startsWith("weft/uploads/")).length;
  equal((await keys("weft/uploads/")).length, 1, "folders in the bucket");
  await zoe.weft("projects delete liner", { code: 0 });
  await until("the folder to be gone from the bucket", async () => (await keys("weft/uploads/")).length === 0, { timeout: 60_000 });
  equal((await keys()).length, others, "what else is in the bucket");
});
await step("a removed preview's build and caches leave the bucket at the control plane's next look, and nothing else does", async () => {
  const { start, op } = ownControl(4784);
  const { url, gone } = await database("weft_walk_gone");
  // It looks as it starts and every ten minutes: started again, it looks at once.
  const starts = () => start("gone", { WEFT_DATABASE_URL: url, WEFT_STORAGE_PRIVATE_ENDPOINTS: "1" });
  let stop = await starts();
  try {
    await op(["storage", "connect", "--endpoint", S3, "--region", "us-east-1", "--bucket", bucket, "--prefix", "gone", "--access-key-id", "walk-key"], { stdin: "walk-secret\n", code: 0 });
    await op("projects create reissue --repo acme/album", { code: 0 });
    const project = (await op("--json projects get reissue", { code: 0 })).json().id;
    // No server builds them: what one would have sent is put there with the team's own key.
    const made = async (...args) => { const one = (await op(["--json", "deploy", "reissue", ...args], { code: 0 })).json(); return (one.deployment ?? one).id; };
    const [live, preview] = [await made(), await made("--branch", "liner-notes")];
    const own = (id) => [`gone/image-cache/${project}/${id}/a.webp`, `gone/images/${project}/${id}.tar.gz`, `gone/isr/${project}/${id}/b.html`];
    const others = [...own(live), `gone/blobs/${project}/${preview}.txt`, `gone/cache/${project}/previews.tar.gz`, `not-wefts/images/${project}/${preview}.tar.gz`];
    for (const key of [...own(preview), ...others]) equal((await ask(signed(`${S3}/${bucket}/${key}`, "PUT"), { method: "PUT", body: "x", what: "a file" })).status, 200, key);
    const there = async () => (await keys()).filter((key) => key.includes(project));
    equal((await there()).length, 9, "what the bucket holds of the project");
    await op("previews remove reissue liner-notes", { code: 0 });
    await stop();
    stop = await starts();
    await until("the preview's to be gone", async () => (await there()).length === others.length, { timeout: 30_000 });
    equal(await there(), [...others].sort(), "what stays");
  } finally {
    await stop();
    await gone();
  }
});
let e;
await step("a server is not drained while the bucket lacks the build of an app from a folder, and says so; once the bucket holds it, the app moves", async () => {
  e = await server(zoe, { name: "sto", address: "127.0.0.47" });
  const project = (await zoe.weft("--json projects get sleeve", { code: 0 })).json().id;
  // As before its server has sent it, which it does within minutes once a bucket is connected.
  const [build] = await until("the folder's build in the bucket", async () => { const all = await keys(`weft/images/${project}/`); return all.length > 0 && all; }, { timeout: 60_000 });
  const archive = await ask(signed(`${S3}/${bucket}/${build}`), { short: () => "an archive" });
  await ask(signed(`${S3}/${bucket}/${build}`, "DELETE"), { method: "DELETE" });
  equal((await keys(`weft/images/${project}/`)).length, 0, "builds of sleeve in the bucket");
  const refused = await zoe.weft(["servers", "drain", d.id], { code: 6 });
  includes(refused.all, "the build of sleeve's production, which was deployed from a folder, is not in the team's bucket yet", "why it is not drained");
  lacks((await zoe.weft("servers list", { code: 0 })).out, "moving ", "the servers");
  equal((await ask(signed(`${S3}/${bucket}/${build}`, "PUT"), { method: "PUT", body: archive.bytes, what: "the build, as its server sent it" })).status, 200, "putting it back");
  await zoe.weft(["servers", "drain", d.id], { code: 0 });
  await until("sleeve to answer on the other server", async () => (await e.visit(sleeve)).text.includes("album from a folder"), { timeout: 200_000, every: 1000 });
  lacks((await zoe.weft("activity", { code: 0 })).out, "stopped moving", "the activity log");
}, { timeout: 300_000 });
await step("disconnecting leaves what is in the bucket where it is, and the app serving", async () => {
  const before = (await keys()).length;
  await zoe.weft("storage disconnect", { code: 0 });
  await zoe.weft("storage disconnect", { code: 5 });
  equal((await keys()).length, before, "the bucket's objects");
  equal((await d.visit(album)).status, 200, "album");
});
await d?.die();
await e?.die();
done();
