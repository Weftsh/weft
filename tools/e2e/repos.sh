#!/bin/bash
# The repositories, as bare repos the agent clones through the GitHub stand-in (WEFT_GIT_BASE=http://127.0.0.1:4701).
set -eu
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
E=${WEFT_E2E:-/tmp/weft-e2e}
rm -rf $E/git $E/work && mkdir -p $E/git/acme $E/work
commit() { git -C "$1" add -A && git -C "$1" -c user.name=e2e -c user.email=e2e@example.com commit -qm "$2"; }
# A static site: clean URLs, a redirect, a header, an image to optimise.
W=$E/work/site; mkdir -p $W/public; cd $W; git init -q -b main
cat > vercel.json <<'J'
{ "cleanUrls": true, "outputDirectory": "public",
  "redirects": [{ "source": "/old", "destination": "/about", "permanent": true }],
  "headers": [{ "source": "/(.*)", "headers": [{ "key": "x-weft-e2e", "value": "site" }] }],
  "images": { "sizes": [64, 128], "formats": ["image/webp"] } }
J
echo '<h1>site v1</h1>' > public/index.html; echo '<h1>about</h1>' > public/about.html
# An 8 by 4 PNG, made here so the repo holds no binary file.
python3 -c 'import struct,zlib,sys
row=b"\x00"+b"\xcc\x78\x5c"*8
chunk=lambda t,d: struct.pack(">I",len(d))+t+d+struct.pack(">I",zlib.crc32(t+d))
sys.stdout.buffer.write(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",8,4,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(row*4))+chunk(b"IEND",b""))' > public/photo.png
commit $W v1; git clone -q --bare $W $E/git/acme/site.git
# A Node server: reads its variables, logs each request, answers a cron. /slow takes two seconds (a spike that
# holds requests open); /whoami answers which replica took it.
W=$E/work/shop; mkdir -p $W; cd $W; git init -q -b main
cat > package.json <<'J'
{ "name": "shop", "private": true, "scripts": { "start": "node server.js" } }
J
cat > server.js <<'J'
const http = require("http");
const crypto = require("crypto");
const server = http.createServer((req, res) => {
  console.log(`${req.method} ${req.url}`);
  // A background job (decision 0057): who sent it, and whether with this app's own key.
  const job = req.headers["x-weft-job-id"];
  const whose = req.headers.authorization === `Bearer ${process.env.WEFT_TOKEN}` ? "its own key" : "another key";
  if (job) console.log(`job ${job} attempt ${req.headers["x-weft-job-attempt"]} as ${req.headers["user-agent"]} with ${whose}`);
  res.setHeader("content-type", "text/plain");
  if (req.url === "/api/fail") { res.statusCode = 500; return res.end("failed on purpose\n"); }
  const answer = () => res.end(`shop ${process.env.VERSION || "v1"} greeting=${process.env.GREETING} path=${req.url}\n`);
  if (req.url === "/whoami") return res.end(`${process.pid}\n`);
  if (req.url === "/who") return res.end(`${who(req.headers["x-weft-identity"], req.headers.host)}\n`);
  if (req.url === "/caller") return res.end(`${caller(req.headers["x-weft-caller"], req.headers.host)}\n`);
  if (req.url.startsWith("/slow")) return setTimeout(answer, 2000);
  answer();
});
// Who the router says opened the app (decision 0059), checked with the key its server gave this process: Node's
// own crypto, no SDK.
function who(token, host) {
  if (!token) return "nobody";
  try {
    const [header, claims, signature] = token.split(".");
    const key = crypto.createPublicKey({ key: JSON.parse(process.env.WEFT_IDENTITY_KEY), format: "jwk" });
    const good = crypto.verify(null, Buffer.from(`${header}.${claims}`), key, Buffer.from(signature, "base64url"));
    const said = JSON.parse(Buffer.from(claims, "base64url"));
    const now = Date.now() / 1000;
    const holds = said.iss === "weft" && said.aud === host && said.iat <= now && now < said.exp;
    if (good && holds) return `${said.login}, checked, for ${said.exp - said.iat} s`;
  } catch {}
  return "a header that does not check";
}
// Which of the team's apps called (decision 0167), checked with the same key.
function caller(token, host) {
  if (!token) return "called by no app";
  try {
    const [header, claims, signature] = token.split(".");
    const key = crypto.createPublicKey({ key: JSON.parse(process.env.WEFT_IDENTITY_KEY), format: "jwk" });
    const good = crypto.verify(null, Buffer.from(`${header}.${claims}`), key, Buffer.from(signature, "base64url"));
    const said = JSON.parse(Buffer.from(claims, "base64url"));
    const now = Date.now() / 1000;
    const holds = said.iss === "weft" && said.aud === host && said.iat <= now && now < said.exp;
    if (good && holds) return `called by ${said.sub}, checked, at ${host}`;
  } catch {}
  return "a caller header that does not check";
}
// A WebSocket that answers each short text message with what it heard (RFC 6455, frames under 126 bytes).
server.on("upgrade", (req, socket) => {
  const key = req.headers["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
  const accept = crypto.createHash("sha1").update(key).digest("base64");
  socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
  console.log(`socket opened at ${req.url}`);
  socket.on("data", (frame) => {
    if ((frame[0] & 0x0f) === 8) return socket.end();
    const mask = frame.subarray(2, 6);
    const text = Buffer.from(frame.subarray(6, 6 + (frame[1] & 0x7f)).map((b, i) => b ^ mask[i % 4]));
    const reply = Buffer.from(`shop ${process.env.VERSION || "v1"} heard: ${text}`);
    socket.write(Buffer.concat([Buffer.from([0x81, reply.length]), reply]));
  });
});
server.listen(process.env.PORT, () => console.log(`listening on ${process.env.PORT}`));
J
cat > vercel.json <<'J'
{ "crons": [{ "path": "/api/tick", "schedule": "* * * * *" }] }
J
commit $W v1; git clone -q --bare $W $E/git/acme/shop.git
# A Node server that calls the team's other apps by name (decision 0167): /call/<project>/<path> asks
# http://<project>.internal/<path> and says what came back.
W=$E/work/front; mkdir -p $W; cd $W; git init -q -b main
cat > package.json <<'J'
{ "name": "front", "private": true, "scripts": { "start": "node server.js" } }
J
cat > server.js <<'J'
const http = require("http");
const fs = require("fs");
http.createServer((req, res) => {
  res.setHeader("content-type", "text/plain");
  if (req.url === "/hosts") return res.end(fs.readFileSync("/etc/hosts"));
  const [, project, ...path] = req.url.split("/").slice(1);
  if (req.url.split("/")[1] !== "call" || !project) return res.end("front v1\n");
  http.get(`http://${project}.internal/${path.join("/")}`, (answer) => {
    let body = "";
    answer.on("data", (chunk) => (body += chunk));
    answer.on("end", () => res.end(`${project} answered ${answer.statusCode}: ${body}`));
  }).on("error", (error) => res.end(`${project} could not be called: ${error.message}\n`));
}).listen(process.env.PORT);
J
commit $W v1; git clone -q --bare $W $E/git/acme/front.git
# A build that leaves the Build Output API's .vercel/output, as Next.js and SvelteKit's adapters do: pages, a Node
# function, an edge function, and middleware that redirects, refuses, rewrites, or lets a request on with a header
# and a cookie. Written by a shell script, so the build fetches nothing from npm.
W=$E/work/edge; mkdir -p $W; cd $W; git init -q -b main
echo '{ "buildCommand": "sh build.sh" }' > vercel.json
cat > build.sh <<'SH'
set -e
O=.vercel/output; mkdir -p $O/static $O/functions/render.func $O/functions/api/edge.func $O/functions/_middleware.func
cat > $O/config.json <<'J'
{ "version": 3, "routes": [
  { "src": "^/(?:account|old|beta|api)(?:/.*)?$", "middlewarePath": "_middleware", "override": true, "continue": true },
  { "handle": "filesystem" },
  { "src": "^/api/edge$", "dest": "/api/edge" },
  { "src": "/.*", "dest": "/render" } ],
  "overrides": { "about.html": { "path": "about" } } }
J
echo '<h1>home</h1>' > $O/static/index.html; echo '<h1>about</h1>' > $O/static/about.html
echo '{ "runtime": "nodejs22.x", "handler": "index.js", "launcherType": "Nodejs" }' > $O/functions/render.func/.vc-config.json
echo '{ "runtime": "edge", "entrypoint": "index.js" }' | tee $O/functions/api/edge.func/.vc-config.json > $O/functions/_middleware.func/.vc-config.json
for f in render api/edge _middleware; do echo '{ "type": "module" }' > $O/functions/$f.func/package.json; done
cat > $O/functions/render.func/index.js <<'J'
export default (req, res) => res.end(`rendered ${req.url} for ${req.headers["x-member"] || "a visitor"}\n`);
J
cat > $O/functions/api/edge.func/index.js <<'J'
export default (request) => new Response(`edge ${new URL(request.url).pathname} member=${request.headers.get("x-member")}\n`);
J
cat > $O/functions/_middleware.func/index.js <<'J'
export default (request) => {
  const url = new URL(request.url);
  const member = (request.headers.get("cookie") || "").match(/member=(\w+)/)?.[1];
  if (url.pathname === "/old") return Response.redirect(new URL("/about", url), 307);
  if (url.pathname.startsWith("/account") && !member) return new Response("sign in first\n", { status: 401 });
  if (url.pathname === "/beta") return new Response(null, { headers: { "x-middleware-rewrite": new URL("/about", url).href } });
  return new Response(null, { headers: {
    "x-middleware-next": "1", "x-middleware-request-x-member": member || "nobody",
    "set-cookie": "seen=1; Path=/", "x-served-by": "middleware" } });
};
J
SH
commit $W v1; git clone -q --bare $W $E/git/acme/edge.git
# A Node server that counts the requests it has answered, in memory: what a frozen app's snapshot keeps (flow 31).
W=$E/work/counter; mkdir -p $W; cd $W; git init -q -b main
cat > package.json <<'J'
{ "name": "counter", "private": true, "scripts": { "start": "node server.js" } }
J
cat > server.js <<'J'
let count = 0;
require("http").createServer((req, res) => res.end(`${++count}\n`)).listen(process.env.PORT);
J
commit $W v1; git clone -q --bare $W $E/git/acme/counter.git
# A build that looks for what it must not see (decision 0062): the agent's token and settings, the agent's data and
# the server's processes, after installing a package from npm; what it saw is the site it deploys.
W=$E/work/probe; mkdir -p $W; cd $W; git init -q -b main
cat > package.json <<'J'
{ "name": "probe", "private": true, "dependencies": { "left-pad": "1.3.0" }, "scripts": { "build": "sh probe.sh" } }
J
echo '{ "outputDirectory": "out" }' > vercel.json
cat > probe.sh <<J
mkdir -p out
seen() { if cat "\$1" >/dev/null 2>&1; then echo "READ \$1"; else echo "cannot read \$1"; fi; }
{
  echo "built as uid \$(id -u), in \$(pwd)"
  node -e 'console.log("left-pad installed:", require("left-pad")("x", 3, "."))'
  seen $E/agent-token
  seen /etc/weft/agent.env
  seen /etc/shadow
  [ -z "\$PROBE_FILE" ] || seen "\$PROBE_FILE"
  echo "the agent's data: \$(ls $E/data-a 2>&1)"
  echo "processes seen: \$(ls /proc | grep -c '^[0-9]')"
} > out/index.txt 2>&1
cat out/index.txt
J
commit $W v1; git clone -q --bare $W $E/git/acme/probe.git
# A repository that asks for its runtime (decision 0090): Node 20 by engines.node and pnpm by packageManager, which
# the agent fetches; its build and its server say which they ran on.
W=$E/work/runtime; mkdir -p $W; cd $W; git init -q -b main
cat > package.json <<'J'
{ "name": "runtime", "private": true, "engines": { "node": "20.x" }, "packageManager": "pnpm@9.15.0",
  "scripts": { "build": "node -e \"require('fs').writeFileSync('built.txt', process.version + ' with pnpm ' + process.env.npm_config_user_agent)\"", "start": "node server.js" } }
J
cat > server.js <<'J'
const fs = require("fs");
const { execSync } = require("child_process");
require("http").createServer((req, res) => {
  const pnpm = execSync("pnpm --version").toString().trim();
  res.end(`built on ${fs.readFileSync("built.txt", "utf8")}; running on ${process.version}, pnpm ${pnpm}\n`);
}).listen(Number(process.env.PORT), "127.0.0.1");
J
commit $W v1; git clone -q --bare $W $E/git/acme/runtime.git
# pnpm from 12, a program per kind of server that the agent puts in place of its package's placeholders (decision 0090).
W=$E/work/pnpm12; mkdir -p $W; cd $W; git init -q -b main
cat > package.json <<'J'
{ "name": "pnpm12", "private": true, "engines": { "node": "22.x" }, "packageManager": "pnpm@12.26.0",
  "scripts": { "build": "node -e \"require('fs').writeFileSync('built.txt', process.version + ' with ' + process.env.npm_config_user_agent)\"", "start": "node server.js" } }
J
cat > server.js <<'J'
const fs = require("fs");
const { execSync } = require("child_process");
require("http").createServer((req, res) => {
  const pnpm = execSync("pnpm --version").toString().trim();
  const pn = execSync("pn --version").toString().trim();
  res.end(`built on ${fs.readFileSync("built.txt", "utf8")}; running on ${process.version}, pnpm ${pnpm}, pn ${pn}\n`);
}).listen(Number(process.env.PORT), "127.0.0.1");
J
commit $W v1; git clone -q --bare $W $E/git/acme/pnpm12.git

# A monorepo's app folder deployed on its own: its vercel.json runs pnpm, and nothing in it names pnpm (no lockfile,
# no packageManager), so the server provides pnpm at its latest, as Vercel's build image has it (flow 105).
W=$E/work/monoapp; mkdir -p $W; cd $W; git init -q -b main
cat > package.json <<'J'
{ "name": "monoapp", "private": true,
  "scripts": { "build": "mkdir -p out && node -e \"console.log('built with ' + process.env.npm_config_user_agent)\" > out/index.html" } }
J
cat > vercel.json <<'J'
{ "installCommand": "pnpm install", "buildCommand": "pnpm run build", "outputDirectory": "out" }
J
commit $W v1; git clone -q --bare $W $E/git/acme/monoapp.git
# Python's single-threaded server, each answer after a tenth of a second: requests to it wait their turn, so its
# answers grow slower with each one in flight, as an app that answers one at a time does (decision 0170, flow 159).
W=$E/work/queue; mkdir -p $W; cd $W; git init -q -b main
echo 'web: python3 server.py' > Procfile
cat > server.py <<'P'
import http.server, os, time

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        time.sleep(0.1)
        body = ("queue %d at %s\n" % (os.getpid(), self.path)).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

http.server.HTTPServer(("127.0.0.1", int(os.environ["PORT"])), Handler).serve_forever()
P
commit $W v1; git clone -q --bare $W $E/git/acme/queue.git
echo "repos: acme/site, acme/shop, acme/front, acme/edge, acme/counter, acme/probe, acme/runtime, acme/pnpm12, acme/monoapp, acme/queue"
