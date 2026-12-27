// A folder on this machine, deployed as it is, and what an upload may and may not be.
// Covers: bins/cli/src/{folder,within} crates/*/src/{uploads,upload} crates/contracts/src/catalog_uploads
// Covers: bins/control-plane/src/http/uploads bins/control-plane/src/{archives,upload_sweep}
// Covers: crates/adapters/postgres/src/uploads bins/agent/src/{folder,archive_open,archive_pack}
// Covers: crates/domain/src/local_path
import crypto from "node:crypto";
import fs from "node:fs";
import { api, area, ask, built, check, CP, deploy, done, equal, git, hostOf, includes, lacks, operator, put, quietly, run, SCRATCH, serves, sha256, step, visit, weft, write } from "../lib.mjs";

area("folders", "Deploying a folder on this machine");
const folder = `${SCRATCH}/laptop`;
fs.rmSync(folder, { recursive: true, force: true });
put(folder, {
  Procfile: "web: python3 server.py\n",
  "server.py": `import http.server, os
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = (open("message.txt").read() if self.path == "/" else "\\n".join(sorted(os.listdir("."))) + "\\n").encode()
        self.send_response(200); self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), H).serve_forever()
`,
  "message.txt": "hello from my laptop\n",
  "public/note.html": "<p>a file</p>\n",
  ".env": "SECRET=stays-here\n",
  ".gitignore": "ignored.txt\nnode_modules/\n.env\n",
  "ignored.txt": "stays here too\n",
  "node_modules/x/index.js": "// never sent\n",
});
let host;
let mine = {};
await step("a dry run packs the folder, says what it would send and deploy, and sends nothing", async () => {
  await weft("projects create laptop --repo acme/laptop", { code: 0 });
  const ran = await weft("deploy laptop --folder . --dry-run", { code: 0, cwd: folder });
  includes(ran.all, /Nothing was sent/i);
  includes(ran.all, /Packed 6 files/, "outside git, all but node_modules and .env files");
  await git(folder, "init", "-q");
  includes((await weft("deploy laptop --folder . --dry-run", { code: 0, cwd: folder })).all, /Packed 5 files/, "in a git checkout, what git would commit");
  equal((await weft("--json deployments list laptop", { code: 0 })).json().length, 0, "deployments");
});
await step("started where git's variables name another repository, as in a hook, weft packs its folder by that folder's own rules", async () => {
  const other = `${folder}-other`;
  fs.mkdirSync(other, { recursive: true });
  await git(other, "init", "-q");
  fs.writeFileSync(`${other}/.git/info/exclude`, "message.txt\n");
  const env = { GIT_DIR: `${other}/.git`, GIT_INDEX_FILE: `${other}/.git/index` };
  includes((await weft("deploy laptop --folder . --dry-run", { code: 0, cwd: folder, env })).all, /Packed 5 files/, "what git would commit there");
});
await step("started by a program in another folder than its shell's, weft packs the folder it runs in", async () => {
  const elsewhere = `${folder}-not`;
  fs.mkdirSync(elsewhere, { recursive: true });
  fs.writeFileSync(`${elsewhere}/private.txt`, "not for deploying\n");
  const ran = await weft("deploy laptop --folder . --dry-run", { code: 0, cwd: folder, env: { PWD: elsewhere } });
  const packed = /Packed (\d+) files? .* from (\S+?)\.? /.exec(ran.out);
  write(`run in ${folder} with PWD=${elsewhere} left over, it packs ${packed?.[2]}`);
  equal(packed?.[2], folder, "the folder it packs");
}, { known: "the CLI believes the PWD variable over the folder it runs in (bins/cli/src/link.rs, `folder`), and a program that starts it elsewhere (Node's spawn with cwd, docker exec, a CI step) leaves PWD as it was: `weft deploy --folder .` then packs, uploads and deploys another folder" });
await step("weft deploy --folder deploys it, with no .env, no node_modules and nothing git ignores", async () => {
  await weft("deploy laptop --folder .", { code: 0, cwd: folder });
  await built("laptop");
  host = hostOf((await weft("--json projects get laptop", { code: 0 })).json().url ?? `http://${host}`);
  equal((await serves(host, "/", (a) => a.status === 200)).text, "hello from my laptop\n", "what it serves");
  const names = (await visit(host, "/ls")).text;
  lacks(names, /\.env\b|node_modules|ignored/, "the files on the server");
  equal((await visit(host, "/note.html")).status, 200, "a file of its public/ folder");
});
await step("a folder deployed as a branch is a preview, closed to strangers", async () => {
  fs.writeFileSync(`${folder}/message.txt`, "a change to look at\n");
  await weft("deploy laptop --folder . --branch try-it", { code: 0, cwd: folder });
  const one = await built("laptop");
  await serves(hostOf(one.url), "/", (a) => a.status === 401);
  equal((await visit(host, "/")).text, "hello from my laptop\n", "production");
});
await step("an archive sent by hand is taken at the URL it was given, once, and only if it is what was promised", async () => {
  await quietly(() => run("bash", ["-c", "rm -rf hand && mkdir -p hand/build && cp -r laptop/Procfile laptop/server.py laptop/message.txt hand/build && tar --sort=name --mtime=@1700000000 --owner=0 --group=0 -C hand -czf hand.tgz build"], { cwd: SCRATCH }));
  const bytes = fs.readFileSync(`${SCRATCH}/hand.tgz`);
  const place = (await weft(["--json", "uploads", "create", "laptop", "--bytes", String(bytes.length), "--sha256", sha256(bytes)], { code: 0 })).json();
  write(`an upload has ${Object.keys(place).sort().join(", ")}`);
  const id = place.id ?? place.upload;
  const early = await weft(["deploy", "laptop", "--upload", id]);
  equal(early.code, 6, "deploying it before it arrived");
  const url = new URL(place.url, CP);
  const other = crypto.randomBytes(bytes.length);
  // The control plane holds it for a team with no bucket, and takes it with the token that asked; a bucket's URL is signed.
  mine = place.place === "control_plane" || url.origin === CP ? { authorization: `Bearer ${operator()}` } : {};
  equal((await ask(url.href, { method: place.method ?? "PUT", body: bytes, headers: { "content-length": bytes.length }, who: "nobody" })).status, 401, "sent with no token");
  const wrong = await ask(url.href, { method: place.method ?? "PUT", body: other, headers: { ...mine, "content-type": "application/gzip", "content-length": other.length, ...(place.headers ?? {}) } });
  write(`another file of the same size: ${wrong.status}`);
  const sent = await ask(url.href, { method: place.method ?? "PUT", body: bytes, headers: { ...mine, "content-type": "application/gzip", "content-length": bytes.length, ...(place.headers ?? {}) } });
  check(sent.status < 300, `the archive answered ${sent.status} ${sent.text}`);
  await weft(["deploy", "laptop", "--upload", id], { code: 0 });
  await built("laptop");
  await serves(host, "/", (a) => a.text === "a change to look at\n");
  equal((await weft(["deploy", "laptop", "--upload", id])).code, 5, "deploying it once its build has ended");
});
await step("an archive that is too big, or not hashed as one is, is refused before it is sent", async () => {
  await weft(["uploads", "create", "laptop", "--bytes", "104857601", "--sha256", "a".repeat(64)], { code: 3 });
  await weft(["uploads", "create", "laptop", "--bytes", "100", "--sha256", "xyz"], { code: 3 });
  equal((await api("POST", "/v1/projects/laptop/uploads", { token: null, body: { bytes: 1, sha256: "a".repeat(64) } })).status, 401, "with no token");
});
await step("an archive that climbs out of its folder or links outside it leaves nothing of the server's to read", async () => {
  const made = await quietly(() => run("python3", ["-I", "-c", `
import io, tarfile
t = tarfile.open("bad.tgz", "w:gz")
def add(name, data): i = tarfile.TarInfo(name); i.size = len(data); t.addfile(i, io.BytesIO(data))
def link(name, to): i = tarfile.TarInfo(name); i.type = tarfile.SYMTYPE; i.linkname = to; t.addfile(i)
add("build/index.html", b"front")
link("build/passwd.txt", "/etc/passwd")
link("build/up", "../../../../../../etc")
add("build/../../escaped.txt", b"escaped")
t.close()`], { cwd: SCRATCH }));
  equal(made.code, 0, `making it (${made.err})`);
  await weft("projects create climb --repo acme/climb", { code: 0 });
  const bytes = fs.readFileSync(`${SCRATCH}/bad.tgz`);
  const place = (await weft(["--json", "uploads", "create", "climb", "--bytes", String(bytes.length), "--sha256", sha256(bytes)], { code: 0 })).json();
  await ask(new URL(place.url, CP).href, { method: "PUT", body: bytes, headers: { ...mine, "content-type": "application/gzip", "content-length": bytes.length } });
  const ran = await weft(["deploy", "climb", "--upload", place.id ?? place.upload]);
  if (ran.code === 0) {
    const one = await built("climb", { status: null });
    write(`its deployment is ${one.status}: ${one.error ?? ""}`);
    const at = hostOf(one.url);
    await serves(at, "/", (a) => a.text.trim() === "front");
    for (const path of ["/passwd.txt", "/up/passwd", "/up/hostname"]) lacks((await visit(at, path)).text, "root:", path);
  }
});
done();
