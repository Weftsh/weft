#!/bin/bash
# Two repositories, as bare repos the agent clones (WEFT_GIT_BASE=file://.../git).
set -eu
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
http.createServer((req, res) => {
  console.log(`${req.method} ${req.url}`);
  res.setHeader("content-type", "text/plain");
  const answer = () => res.end(`shop ${process.env.VERSION || "v1"} greeting=${process.env.GREETING} path=${req.url}\n`);
  if (req.url === "/whoami") return res.end(`${process.pid}\n`);
  if (req.url.startsWith("/slow")) return setTimeout(answer, 2000);
  answer();
}).listen(process.env.PORT, () => console.log(`listening on ${process.env.PORT}`));
J
cat > vercel.json <<'J'
{ "crons": [{ "path": "/api/tick", "schedule": "* * * * *" }] }
J
commit $W v1; git clone -q --bare $W $E/git/acme/shop.git
echo "repos: acme/site, acme/shop"
