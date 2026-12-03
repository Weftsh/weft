// Writes a Brotli and a gzip copy beside each text file of the static export (`out/`), at the strongest settings,
// once at build time: the control plane sends the copy a browser takes and never compresses as it serves
// (bins/control-plane/src/http/dashboard.rs). A copy no smaller than its file is not written.

import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

const OUT = process.argv[2] ?? "out";
const TEXT = /\.(html|js|mjs|css|json|txt|svg|map|webmanifest|xml)$/;

function* files(dir) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) yield* files(path);
    else if (TEXT.test(name)) yield path;
  }
}

let count = 0;
let raw = 0;
let br = 0;
let gz = 0;
for (const path of files(OUT)) {
  const bytes = readFileSync(path);
  const brotli = brotliCompressSync(bytes, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY,
      [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
    },
  });
  const gzip = gzipSync(bytes, { level: 9 });
  if (brotli.length < bytes.length) writeFileSync(`${path}.br`, brotli);
  if (gzip.length < bytes.length) writeFileSync(`${path}.gz`, gzip);
  count += 1;
  raw += bytes.length;
  br += Math.min(brotli.length, bytes.length);
  gz += Math.min(gzip.length, bytes.length);
}
const kb = (n) => `${Math.round(n / 1024)} KB`;
console.log(`compressed ${count} files in ${OUT}: ${kb(raw)} as written, ${kb(br)} as Brotli, ${kb(gz)} as gzip`);
