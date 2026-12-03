// A first visit to the dashboard and two after it, over a throttled link: bytes on the wire and the time to the
// load event (decision 0042, "Fast by construction"). `node web/dashboard/scripts/visit-timing.mjs [url] [slow]`,
// against a running control plane; `slow` is 1.6 Mbps with 150 ms round trips, otherwise 9 Mbps with 60 ms.

import { chromium } from "@playwright/test";

const url = process.argv[2] ?? "http://127.0.0.1:4700/";
const link = process.argv[3] === "slow" ? { mbps: 1.6, latency: 150 } : { mbps: 9, latency: 60 };

const browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {});
const context = await browser.newContext();
const page = await context.newPage();
const cdp = await context.newCDPSession(page);
await cdp.send("Network.enable");
await cdp.send("Network.emulateNetworkConditions", {
  offline: false,
  latency: link.latency,
  downloadThroughput: (link.mbps * 1e6) / 8,
  uploadThroughput: (link.mbps * 1e6) / 16,
});
let bytes = 0;
cdp.on("Network.loadingFinished", (event) => {
  bytes += event.encodedDataLength;
});
console.log(`${url} over ${link.mbps} Mbps with ${link.latency} ms round trips`);
for (const visit of ["first", "again", "again"]) {
  bytes = 0;
  const started = Date.now();
  await page.goto(url, { waitUntil: "load" });
  const loaded = Date.now() - started;
  await page.waitForTimeout(300);
  console.log(`${visit} visit: load event at ${loaded} ms, ${Math.round(bytes / 1024)} KB on the wire`);
}
await browser.close();
