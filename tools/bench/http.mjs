// Times HTTP requests the way a person or a script makes them: one after another on a kept-alive connection
// (latency: p50, p99), then many at once (throughput). Nothing but Node: `node tools/bench/http.mjs <url> [header
// lines...]`, a header as `Name: value`. A token goes in through the environment (`BENCH_TOKEN` becomes a bearer),
// never on the command line. BENCH_SERIAL and BENCH_CONCURRENCY and BENCH_TOTAL change how many.

import http from "node:http";

const [url, ...headerLines] = process.argv.slice(2);
if (!url) {
  console.error("usage: node tools/bench/http.mjs <url> [Name: value ...]");
  process.exit(2);
}
const headers = Object.fromEntries(
  headerLines.map((line) => {
    const at = line.indexOf(":");
    return [line.slice(0, at).trim(), line.slice(at + 1).trim()];
  }),
);
if (process.env.BENCH_TOKEN) headers.authorization = `Bearer ${process.env.BENCH_TOKEN}`;
const serial = Number(process.env.BENCH_SERIAL ?? 500);
const concurrency = Number(process.env.BENCH_CONCURRENCY ?? 32);
const total = Number(process.env.BENCH_TOTAL ?? 5000);

const agent = new http.Agent({ keepAlive: true, maxSockets: concurrency });
const once = () =>
  new Promise((resolve, reject) => {
    const started = process.hrtime.bigint();
    const req = http.get(url, { agent, headers }, (res) => {
      let bytes = 0;
      res.on("data", (chunk) => (bytes += chunk.length));
      res.on("end", () => resolve({ status: res.statusCode, bytes, ns: process.hrtime.bigint() - started }));
    });
    req.on("error", reject);
  });

const ms = (ns) => Number(ns) / 1e6;
const quantile = (sorted, q) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];

const first = await once();
const times = [];
for (let i = 0; i < serial; i++) times.push((await once()).ns);
times.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

let sent = 0;
const statuses = new Map();
const started = process.hrtime.bigint();
await Promise.all(
  Array.from({ length: concurrency }, async () => {
    while (sent < total) {
      sent++;
      const { status } = await once();
      statuses.set(status, (statuses.get(status) ?? 0) + 1);
    }
  }),
);
const seconds = ms(process.hrtime.bigint() - started) / 1000;
agent.destroy();

console.log(
  JSON.stringify({
    url,
    status: first.status,
    bytes: first.bytes,
    p50_ms: +ms(quantile(times, 0.5)).toFixed(3),
    p99_ms: +ms(quantile(times, 0.99)).toFixed(3),
    per_second: Math.round(total / seconds),
    concurrency,
    statuses: Object.fromEntries(statuses),
  }),
);
