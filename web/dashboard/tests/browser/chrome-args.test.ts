// Run by tests/shards.mjs once its first shard has ended: it starts a browser of its own.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { chromium } from "@playwright/test";

import { CHROME_ARGS } from "../chrome-args.ts";

// CI run 52131748093: `page.setViewportSize: Test ended.`, with the page waiting in cc::Layer::SetBounds for a commit that
// waited for the frame before it. It comes once in some 1,700 loads, so what is held here is what makes it possible.
test("no page begins a frame before the last one is shown", async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || undefined, args: CHROME_ARGS });
  try {
    const page = await browser.newPage();
    await page.goto("about:blank");
    const chrome = await browser.newBrowserCDPSession();
    const { processInfo } = await chrome.send("SystemInfo.getProcessInfo");
    const pages = processInfo.filter(({ type }) => type === "renderer");
    assert.ok(pages.length > 0);
    for (const { id } of pages) {
      const started = readFileSync(`/proc/${id}/cmdline`, "utf8");
      assert.match(started, /--type=renderer/);
      assert.doesNotMatch(started, /--enable-main-frame-before-activation/);
    }
  } finally {
    await browser.close();
  }
});
