// The commands weft.sh shows (specs/features/site/pages.feature), copied as a visitor copies them and read by a shell.

import { execFileSync } from "node:child_process";

import { expect, type Page } from "@playwright/test";

import { STARTER } from "../../src/content";
import { PATHS, Then } from "./common";

/** What is on the clipboard after dragging from the first `from` to the last `to` in `within`, and copying. */
const copied = async (page: Page, within: string, from: string, to: string) => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.locator(within).evaluate(
    (block, ends) => {
      const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
      const texts: Text[] = [];
      while (walker.nextNode()) texts.push(walker.currentNode as Text);
      const first = texts.find((text) => text.data.includes(ends.from));
      const last = texts.findLast((text) => text.data.includes(ends.to));
      if (!first || !last) throw new Error(`no "${ends.from}" to "${ends.to}" to select`);
      window
        .getSelection()
        ?.setBaseAndExtent(first, first.data.indexOf(ends.from), last, last.data.lastIndexOf(ends.to) + ends.to.length);
    },
    { from, to },
  );
  await page.keyboard.press("ControlOrMeta+C");
  return page.evaluate(() => navigator.clipboard.readText());
};

/** What bash runs when `text` is pasted into it: each call of `command`, as the arguments it was given. */
const calls = (command: string, text: string) => {
  const script = `${command}() { printf '%s\\0' "$@"; printf '\\n'; }\n${text}\n`;
  const out = execFileSync("/bin/bash", ["--norc", "-e"], {
    input: script,
    encoding: "utf8",
    env: { PATH: "/nonexistent" },
  });
  return out
    .split("\n")
    .filter((line) => line !== "")
    .map((line) => line.split("\0").slice(0, -1));
};

Then("each block of its commands is copied as the commands themselves, a line each", async ({ page }) => {
  for (const [i, { code }] of STARTER.commands.entries()) {
    const commands = code.replaceAll(/^\$ /gm, "");
    const text = await copied(
      page,
      `figure.annotated li:nth-child(${i + 1})`,
      "weft",
      commands.split(" ").at(-1) ?? "",
    );
    expect(text).toBe(commands);
  }
});

Then(
  "its sample call, copied into a shell, is one {string} that posts the sample",
  async ({ page }, command: string) => {
    const text = await copied(page, ".tools-preview", command, "}'");
    expect(text).not.toMatch(/^\s*$/m);
    const [call = [], ...more] = calls(command, text);
    expect(more).toEqual([]);
    const head = ["-s", "https://weft.sh/api/tools/vps-size", "-H", "content-type: application/json", "-d"];
    expect(call.slice(0, -1)).toEqual(head);
    const sample = { framework: "next", productions: 2, database: "managed-postgres" };
    expect(JSON.parse(call.at(-1) ?? "")).toEqual(sample);
  },
);

Then("its terminal's command is copied as {string}", async ({ page }, command: string) => {
  expect(await copied(page, ".hero figure.transcript", command, command)).toBe(command);
  expect((await page.locator(".hero figure.transcript pre").innerText()).trim()).toBe(command);
});

Then("its report's command is copied on one line, as {string} and what reads it", async ({ page }, command: string) => {
  const text = await copied(page, "section[aria-labelledby=seen-title] figure.transcript", command, ")'");
  expect(text.startsWith(`${command} | jq '`), text).toBe(true);
  expect(text).not.toContain("\n");
});

Then("no page draws a command's prompt anywhere but on such a block", async ({ page }) => {
  let blocks = 0;
  for (const path of PATHS) {
    await page.goto(path);
    const { loose, inBlocks } = await page.evaluate(() => {
      const drawn = [...document.querySelectorAll("body *")].filter((e) =>
        getComputedStyle(e, "::before").content.startsWith('"$'),
      );
      const loose = drawn.filter((e) => !e.closest("pre.commands")).map((e) => e.outerHTML.slice(0, 120));
      return { loose, inBlocks: drawn.length - loose.length };
    });
    expect(loose, `${path}: draw these with components/Commands.astro`).toEqual([]);
    blocks += inBlocks;
  }
  expect(blocks, "commands drawn on the site").toBeGreaterThan(0);
});
