// The picture a link to weft.sh shows on X, LinkedIn and in chats (public/og.png, 1200x630), drawn from the
// site's own words in src/content.ts: change the words there, run `pnpm share-image`, commit the picture.
// Never edit the picture by hand. Uses Chrome (CHROME_PATH) through Playwright, and the self-hosted fonts.

import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";
import { HOME, SITE } from "../src/content.ts";

const font = (path) => readFileSync(fileURLToPath(import.meta.resolve(path))).toString("base64");
const grotesk = font("@fontsource/space-grotesk/files/space-grotesk-latin-700-normal.woff2");
const inter = font("@fontsource/inter/files/inter-latin-500-normal.woff2");
const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;");

const html = `<!doctype html><html><head><style>
@font-face{font-family:G;src:url(data:font/woff2;base64,${grotesk}) format("woff2");font-weight:700}
@font-face{font-family:I;src:url(data:font/woff2;base64,${inter}) format("woff2");font-weight:500}
*{margin:0;box-sizing:border-box}
body{width:1200px;height:630px;background:#f7f7f5;color:#111214;font-family:I;padding:72px 80px;
  display:flex;flex-direction:column;justify-content:space-between}
.logo{font-family:G;font-size:40px}
h1{font-family:G;font-size:92px;line-height:1.02;letter-spacing:-0.02em}
.foot{display:flex;justify-content:space-between;align-items:center;font-size:28px;color:#3d4047}
.pill{background:#e3f1ec;color:#0b5e48;border-radius:999px;padding:10px 22px;font-size:26px}
</style></head><body>
<div class="logo">${escape(SITE.name)}</div>
<h1>${HOME.headline.map(escape).join("<br>")}</h1>
<div class="foot"><span>${escape(new URL(SITE.url).host)}</span><span class="pill">${escape(HOME.badge)}</span></div>
</body></html>`;

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || undefined, args: ["--no-sandbox"] });
try {
  const page = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
  await page.setContent(html, { waitUntil: "load" });
  await page.evaluate(() => document.fonts.ready);
  const out = fileURLToPath(new URL("../public/og.png", import.meta.url));
  writeFileSync(out, await page.screenshot({ type: "png" }));
  console.log(`wrote ${out}`);
} finally {
  await browser.close();
}
