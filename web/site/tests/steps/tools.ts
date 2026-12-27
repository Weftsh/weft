// Tools scenarios (specs/features/site/tools.feature): calculator + vercel.json checker APIs and UIs.

import { expect } from "@playwright/test";

import { DESKTOP, PHONE, Then, When, state } from "./common";

When("an agent posts to {string} with:", async ({ request }, path: string, table: { rawTable: string[][] }) => {
  const body: Record<string, number> = {};
  for (const [key, value] of table.rawTable) {
    body[key] = Number(value);
  }
  const answer = await request.post(path, { data: body });
  state.read = JSON.stringify({
    status: answer.status(),
    body: await answer.json(),
  });
});

When("an agent posts JSON to {string} with body:", async ({ request }, path: string, body: string) => {
  const answer = await request.post(path, {
    data: JSON.parse(body),
    headers: { "content-type": "application/json" },
  });
  state.read = JSON.stringify({
    status: answer.status(),
    body: await answer.json(),
  });
});

Then("the answer is JSON with Weft cheaper than Vercel and source {string}", async ({}, source: string) => {
  const { status, body } = JSON.parse(state.read) as {
    status: number;
    body: {
      source: string;
      vercel: { total_usd: number };
      weft: { total_usd: number };
      savings: { monthly_usd: number; annual_usd: number; percent: number };
    };
  };
  expect(status).toBe(200);
  expect(body.source).toBe(source);
  expect(body.weft.total_usd).toBeLessThan(body.vercel.total_usd);
  expect(body.savings.monthly_usd).toBe(body.vercel.total_usd - body.weft.total_usd);
  expect(body.savings.annual_usd).toBeCloseTo(body.savings.monthly_usd * 12, 2);
  expect(body.savings.percent).toBeGreaterThan(0);
});

Then("the answer is HTTP {int} with a schema hint for {string}", async ({}, status: number, field: string) => {
  const parsed = JSON.parse(state.read) as {
    status: number;
    body: { schema?: { properties?: Record<string, unknown> }; fields?: Record<string, string>; error?: string };
  };
  expect(parsed.status).toBe(status);
  expect(parsed.body.schema?.properties?.[field]).toBeTruthy();
  expect(parsed.body.error).toBeTruthy();
});

When(
  "a visitor opens the Vercel calculator with seats {int} and bandwidth {int} on a desktop",
  async ({ page }, seats: number, bandwidth: number) => {
    await page.setViewportSize(DESKTOP);
    await page.goto(`/tools/vercel-calculator?team_seats=${seats}&monthly_bandwidth_gb=${bandwidth}`);
    await expect(page.locator("#calc-compare")).toBeVisible({ timeout: 15_000 });
  },
);

Then("the form shows seats {int} and bandwidth {int}", async ({ page }, seats: number, bandwidth: number) => {
  await expect(page.locator('input[name="team_seats"]')).toHaveValue(String(seats));
  await expect(page.locator('input[name="monthly_bandwidth_gb"]')).toHaveValue(String(bandwidth));
});

Then("the comparison shows monthly savings", async ({ page }) => {
  await expect(page.locator("#calc-savings")).toBeVisible();
  const text = await page.locator("#savings-monthly").innerText();
  expect(text).toMatch(/\$/);
  await expect(page.locator("#vercel-total")).not.toHaveText("$0");
  await expect(page.locator("#weft-total")).not.toHaveText("$0");
});

Then("each breakdown line keeps at least 8px between its label and amount", async ({ page }) => {
  const offenders = await page.evaluate(() => {
    const bad: string[] = [];
    const lists = document.querySelectorAll<HTMLUListElement>("#vercel-lines, #weft-lines");
    for (const list of lists) {
      for (const li of list.querySelectorAll<HTMLLIElement>(":scope > li")) {
        const label = li.querySelector<HTMLElement>(":scope > span:first-child");
        const amount = li.querySelector<HTMLElement>(":scope > span:last-child");
        if (!label || !amount || label === amount) {
          bad.push("line missing label or amount");
          continue;
        }
        const labelBox = label.getBoundingClientRect();
        const amountBox = amount.getBoundingClientRect();
        const gap = amountBox.x - (labelBox.x + labelBox.width);
        if (!(amountBox.x >= labelBox.x + labelBox.width + 8)) {
          bad.push(`"${label.textContent}"→"${amount.textContent}" gap ${gap.toFixed(1)}px (need ≥8px)`);
        }
      }
    }
    return bad;
  });
  expect(offenders, offenders.join("; ")).toEqual([]);
});

Then("downloading the PNG receipt yields an image", async ({ page }) => {
  const downloadPromise = page.waitForEvent("download");
  await page.locator("#download-receipt").click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toBe("weft-vercel-savings.png");
  const stream = await download.createReadStream();
  expect(stream).toBeTruthy();
  const chunks: Buffer[] = [];
  for await (const chunk of stream!) chunks.push(Buffer.from(chunk));
  const bytes = Buffer.concat(chunks);
  expect(bytes.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))).toBe(true);
});

When("they open the same calculator URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#calc-compare")).toBeVisible({ timeout: 15_000 });
});

Then("the page fits without scrolling sideways", async ({ page }) => {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});

Then("the page links to {string}", async ({ page }, href: string) => {
  await expect(page.locator(`a[href="${href}"]`).first()).toBeVisible();
});

Then("the page mentions {string}", async ({ page }, text: string) => {
  await expect(page.getByText(text)).toBeVisible();
});

Then("{int} tools have no API and say {string}", async ({ page }, count: number, said: string) => {
  await expect(page.locator(".tool-api").getByText(said, { exact: true })).toHaveCount(count);
});

Then("its heading names two of the tools: {string}", async ({ page }, heading: string) => {
  await expect(page.getByRole("heading", { level: 1, name: heading, exact: true })).toBeVisible();
});

Then("it documents {string}", async ({}, snippet: string) => {
  expect(state.read).toContain(snippet);
});

Then("it says Weft is {string} with {string} for each extra server", async ({}, base: string, extra: string) => {
  expect(state.read).toContain(base);
  expect(state.read).toContain(extra);
});

Then(
  "the vercel.json check names supported {string}, mapped {string}, unsupported {string}, and source {string}",
  async ({}, supported: string, mapped: string, unsupported: string, source: string) => {
    const { status, body } = JSON.parse(state.read) as {
      status: number;
      body: {
        source: string;
        supported: { path: string }[];
        mapped: { path: string }[];
        unsupported: { path: string }[];
        grade: string;
      };
    };
    expect(status).toBe(200);
    expect(body.source).toBe(source);
    expect(body.supported.some((n) => n.path === supported)).toBe(true);
    expect(body.mapped.some((n) => n.path === mapped)).toBe(true);
    expect(body.unsupported.some((n) => n.path === unsupported)).toBe(true);
    expect(body.grade).toBeTruthy();
  },
);

Then(
  "the vercel.json check gives grade {string} for {string}, saying {string}",
  async ({}, grade: string, key: string, words: string) => {
    const { status, body } = JSON.parse(state.read) as {
      status: number;
      body: { grade: string; fatal: { path: string; message: string } | null };
    };
    expect(status).toBe(200);
    expect(body.grade).toBe(grade);
    expect(body.fatal?.path).toBe(key);
    expect(body.fatal?.message).toContain(words);
  },
);

Then("it still lists {string} as supported", async ({}, key: string) => {
  const { body } = JSON.parse(state.read) as { body: { supported: { path: string }[] } };
  expect(body.supported.map((note) => note.path)).toEqual([key]);
});

When("a visitor opens the vercel.json checker with preset {string} on a desktop", async ({ page }, preset: string) => {
  await page.setViewportSize(DESKTOP);
  await page.goto(`/tools/vercel-json-check?preset=${preset}`);
  await expect(page.locator("#vj-card")).toBeVisible({ timeout: 15_000 });
});

Then("the compatibility card shows grade {string} or {string}", async ({ page }, a: string, b: string) => {
  const grade = (await page.locator("#vj-grade").innerText()).trim();
  expect([a, b]).toContain(grade);
});

Then("the unsupported list mentions {string}", async ({ page }, path: string) => {
  await expect(page.locator("#vj-unsupported")).toContainText(path);
});

/** Chrome's unstyled `<button>` face; Weft's `.cta` / `.button-quiet` must never leave this. */
const UA_BUTTON_FACE = "rgb(239, 239, 239)";
/** Editorial `--ink` (#1f1e1b) as Chrome reports it for `.cta`. */
const WEFT_INK_FILL = "rgb(31, 30, 27)";

Then("every visible button uses Weft's button styles, not the browser default", async ({ page }) => {
  const offenders = await page.evaluate(
    ({ uaFace, inkFill }) => {
      const bad: string[] = [];
      for (const button of document.querySelectorAll("button")) {
        const style = getComputedStyle(button);
        if (style.display === "none" || style.visibility === "hidden") continue;
        if (button.getClientRects().length === 0) continue;
        const bg = style.backgroundColor;
        const classes = button.className.trim() || "(none)";
        const id = button.id ? `#${button.id}` : button.textContent?.trim().slice(0, 40) || "button";
        const isCta = button.classList.contains("cta");
        const isQuiet = button.classList.contains("button-quiet");
        if (!isCta && !isQuiet) {
          bad.push(`${id}: missing .cta or .button-quiet (class="${classes}")`);
          continue;
        }
        if (bg === uaFace || bg === "rgba(239, 239, 239, 1)") {
          bad.push(`${id}: UA button face ${bg} (class="${classes}")`);
        }
        if (isCta && bg !== inkFill) {
          bad.push(`${id}: .cta background is ${bg}, expected Weft ink ${inkFill}`);
        }
        if (isQuiet) {
          const borderW = Number.parseFloat(style.borderTopWidth);
          if (!(borderW > 0) || style.borderTopStyle === "none") {
            bad.push(`${id}: .button-quiet has no warm border`);
          }
        }
      }
      return bad;
    },
    { uaFace: UA_BUTTON_FACE, inkFill: WEFT_INK_FILL },
  );
  expect(offenders, offenders.join("; ")).toEqual([]);
});

Then("copying the shareable summary yields text with the grade", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.locator("#vj-copy").click();
  const text = await page.evaluate(() => navigator.clipboard.readText());
  const grade = (await page.locator("#vj-grade").innerText()).trim();
  expect(text).toContain(`grade ${grade}`);
});

When("they open the same vercel.json checker URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#vj-card")).toBeVisible({ timeout: 15_000 });
});

Then("each result note stacks its key above its explanation with a clear gap", async ({ page }) => {
  const offenders = await page.evaluate(() => {
    const bad: string[] = [];
    for (const note of document.querySelectorAll<HTMLElement>(".vj-note")) {
      const path = note.querySelector<HTMLElement>(".vj-note-path");
      const msg = note.querySelector<HTMLElement>(".vj-note-msg");
      if (!path || !msg) {
        bad.push("note missing path or message");
        continue;
      }
      const pathBox = path.getBoundingClientRect();
      const msgBox = msg.getBoundingClientRect();
      const gap = msgBox.top - pathBox.bottom;
      if (gap < 3) {
        bad.push(`"${path.textContent}" gap ${gap.toFixed(1)}px (need ≥3px stacked)`);
      }
      // Inline jam would put them on one line with overlapping or equal tops.
      if (Math.abs(pathBox.top - msgBox.top) < 1 && pathBox.right > msgBox.left - 1) {
        bad.push(`"${path.textContent}" key and message share a line`);
      }
    }
    return bad;
  });
  expect(offenders, offenders.join("; ")).toEqual([]);
});

Then("no result note text extends past its list's right edge", async ({ page }) => {
  const offenders = await page.evaluate(() => {
    const bad: string[] = [];
    for (const note of document.querySelectorAll<HTMLElement>(".vj-note")) {
      const list = note.closest("ul");
      if (!list) continue;
      const listRight = list.getBoundingClientRect().right;
      for (const el of note.querySelectorAll<HTMLElement>(".vj-note-path, .vj-note-msg")) {
        const right = el.getBoundingClientRect().right;
        if (right > listRight + 1) {
          bad.push(`"${el.textContent?.slice(0, 48)}" extends ${(right - listRight).toFixed(1)}px past list`);
        }
      }
    }
    return bad;
  });
  expect(offenders, offenders.join("; ")).toEqual([]);
});

Then("it mentions {string} anonymized demand tracking", async ({}, snippet: string) => {
  expect(state.read).toContain(snippet);
});
