// The picture a link to weft.sh shows on X, LinkedIn and in chats (public/og.png, 1200x630), drawn from the
// site's own words in src/content.ts and its loom (src/loom.ts): change them there, run `pnpm share-image`,
// commit the picture. Never edit the picture by hand. Uses Chrome (CHROME_PATH) through Playwright, and the
// self-hosted fonts.

import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";
import { HOME, SITE } from "../src/content.ts";
import { loom } from "../src/loom.ts";

const font = (path) => readFileSync(fileURLToPath(import.meta.resolve(path))).toString("base64");
const serif = font("@fontsource/newsreader/files/newsreader-latin-400-normal.woff2");
const serifItalic = font("@fontsource/newsreader/files/newsreader-latin-400-italic.woff2");
const sans = font("@fontsource/schibsted-grotesk/files/schibsted-grotesk-latin-500-normal.woff2");
const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;");

const tones = { clay: "#c96442", ink: "#1f1e1b", olive: "#6f7548" };
const drawn = loom(HOME.loom.servers, HOME.loom.apps);
const picture = `<svg viewBox="0 0 ${drawn.width} ${drawn.height}" width="${drawn.width}" height="${drawn.height}">
${drawn.warps.map((w) => `<line x1="${w.x}" y1="${w.top}" x2="${w.x}" y2="${w.bottom}" stroke="#1f1e1b" stroke-width="1.8"/>`).join("")}
${drawn.wefts.map((t) => `<path d="${t.d}" fill="none" stroke="${tones[t.tone]}" stroke-width="7" stroke-linecap="round"/>`).join("")}
${drawn.over
  .map(
    (o) =>
      `<line x1="${o.x}" y1="${o.y - 11}" x2="${o.x}" y2="${o.y + 11}" stroke="#f4f1ea" stroke-width="10"/>` +
      `<line x1="${o.x}" y1="${o.y - 11}" x2="${o.x}" y2="${o.y + 11}" stroke="#1f1e1b" stroke-width="1.8"/>`,
  )
  .join("")}
${drawn.wefts.map((t) => `<circle cx="${t.knot.x}" cy="${t.knot.y}" r="5.5" fill="#f4f1ea" stroke="${tones[t.tone]}" stroke-width="3.5"/>`).join("")}
</svg>`;

const html = `<!doctype html><html><head><style>
@font-face{font-family:S;src:url(data:font/woff2;base64,${serif}) format("woff2");font-weight:400}
@font-face{font-family:S;src:url(data:font/woff2;base64,${serifItalic}) format("woff2");font-weight:400;font-style:italic}
@font-face{font-family:G;src:url(data:font/woff2;base64,${sans}) format("woff2");font-weight:500}
*{margin:0;box-sizing:border-box}
body{width:1200px;height:630px;background:#f4f1ea;color:#1f1e1b;font-family:G;padding:64px 72px;
  display:grid;grid-template-columns:1fr 470px;grid-template-rows:auto 1fr auto;column-gap:24px}
.logo{grid-column:1/3;font-family:S;font-size:40px;display:flex;align-items:center;gap:14px}
h1{align-self:center;font-family:S;font-weight:400;font-size:86px;line-height:1;letter-spacing:-0.025em}
.loom{align-self:center;justify-self:end}
.loom svg{width:470px;height:auto}
.foot{grid-column:1/3;display:flex;justify-content:space-between;align-items:center;font-size:24px;color:#68645b;
  border-top:1px solid #d6cebd;padding-top:20px}
.tag{color:#a1462a;letter-spacing:0.08em;text-transform:uppercase;font-size:20px}
</style></head><body>
<div class="logo"><svg width="34" height="34" viewBox="0 0 21 21">
${[3, 9, 15].map((y) => `<rect x="0.5" y="${y - 1.4}" width="20" height="2.8" rx="1.4" fill="#c96442"/>`).join("")}
${[3, 9, 15].map((x) => `<rect x="${x - 1.4}" y="0.5" width="2.8" height="20" rx="1.4" fill="#1f1e1b"/>`).join("")}
${[3, 9, 15]
  .flatMap((y, r) =>
    [3, 9, 15]
      .filter((_, c) => (r + c) % 2 === 0)
      .map((x) => `<rect x="${x - 2.2}" y="${y - 1.4}" width="4.4" height="2.8" fill="#c96442"/>`),
  )
  .join("")}
</svg>${escape(SITE.name)}</div>
<h1>${HOME.headline.map(escape).join("<br>")}</h1>
<div class="loom">${picture}</div>
<div class="foot"><span>${escape(new URL(SITE.url).host)}</span><span class="tag">${escape(HOME.badge)}</span></div>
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
