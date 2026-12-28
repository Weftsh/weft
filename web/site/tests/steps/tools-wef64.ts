// WEF-64 tool steps (VPS size, domain-check, Next.js Dockerfile, badge).

import { expect } from "@playwright/test";

import { DESKTOP, PHONE, Then, When, state } from "./common";

Then(
  "the VPS size answer recommends droplet {string} with total under {int} and source {string}",
  async ({}, slug: string, maxTotal: number, source: string) => {
    const { status, body } = JSON.parse(state.read) as {
      status: number;
      body: {
        source: string;
        total_usd: number;
        droplet: { slug: string; count: number };
        stack: { title: string };
      };
    };
    expect(status).toBe(200);
    expect(body.source).toBe(source);
    expect(body.droplet.slug).toBe(slug);
    expect(body.total_usd).toBeLessThan(maxTotal);
    expect(body.stack.title).toBeTruthy();
  },
);

When(
  "a visitor opens the VPS sizing tool with {int} productions on a desktop",
  async ({ page }, productions: number) => {
    await page.setViewportSize(DESKTOP);
    await page.goto(
      `/tools/vps-size?framework=next&productions=${productions}&previews=1&monthly_bandwidth_gb=50&database=none`,
    );
    await expect(page.locator("#vps-stack")).toBeVisible({ timeout: 15_000 });
  },
);

Then("the stack card shows a monthly total", async ({ page }) => {
  await expect(page.locator("#vps-stack")).toBeVisible();
  await expect(page.locator("#stack-total")).toContainText("$");
});

When("they open the same VPS sizing URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#vps-stack")).toBeVisible({ timeout: 15_000 });
});

Then("the domain check advises CNAME with CAA for letsencrypt and source {string}", async ({}, source: string) => {
  const { status, body } = JSON.parse(state.read) as {
    status: number;
    body: {
      source: string;
      looked_up: boolean;
      recommended: { dns: { type: string }; caa: { value: string }[] };
    };
  };
  expect(status).toBe(200);
  expect(body.source).toBe(source);
  expect(body.looked_up).toBe(false);
  expect(body.recommended.dns.type).toBe("CNAME");
  expect(body.recommended.caa.some((c) => c.value === "letsencrypt.org")).toBe(true);
});

Then("the domain check points {string} at {string}", async ({}, name: string, value: string) => {
  const { status, body } = JSON.parse(state.read) as {
    status: number;
    body: { recommended: { dns: { name: string; value: string } } };
  };
  expect(status).toBe(200);
  expect(body.recommended.dns).toMatchObject({ name, value });
});

Then("the domain check refuses {string} as one of Weft's own domains", async ({}, name: string) => {
  const { status, body } = JSON.parse(state.read) as { status: number; body: { error: string } };
  expect(status).toBe(400);
  expect(body.error).toBe(`${name} is one of Weft's own domains: projects get those by name`);
});

Then(
  "it says the domain check's value ends in the control plane's {string}, {string} on the hosted Weft",
  async ({}, setting: string, hosted: string) => {
    const section = state.read.split("### POST ").find((part) => part.includes("/api/tools/domain-check\n"));
    expect(section).toContain(
      `The value ends in the control plane's \`${setting}\`, which is \`${hosted}\` on the hosted Weft`,
    );
  },
);

When("a visitor opens the domain checker with {string} on a desktop", async ({ page }, domain: string) => {
  await page.setViewportSize(DESKTOP);
  await page.goto(`/tools/domain-check?domain=${encodeURIComponent(domain)}`);
  await expect(page.locator("#dc-card")).toBeVisible({ timeout: 15_000 });
});

Then("the domain card shows a CNAME recommendation", async ({ page }) => {
  await expect(page.locator("#dc-card")).toBeVisible();
  await expect(page.locator("#dc-dns")).toContainText("CNAME");
});

When("they open the same domain checker URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#dc-card")).toBeVisible({ timeout: 15_000 });
});

/** Why a reserved name has no HTTPS, in the API's words. */
const HTTP_ONLY =
  "No public authority issues certificates for this name: its ending is reserved for tests and local networks. Weft serves it over HTTP only. This tool never connects to your host.";

When("they check {string} on the same page", async ({ page }, domain: string) => {
  await page.getByLabel("Domain", { exact: true }).fill(domain);
  await page.locator("#dc-run").click();
  await expect(page.locator("#dc-summary")).toContainText(domain);
});

Then("the domain card says {string} above its DNS record, and why at its end", async ({ page }, warning: string) => {
  const said = page.locator("#dc-card").getByText(warning, { exact: true });
  await expect(said).toBeVisible();
  // Directly under the summary line and directly above the record.
  await expect(page.locator("#dc-summary + p + #dc-dns")).toBeVisible();
  await expect(page.locator("#dc-summary + p")).toHaveText(warning);
  // --clay-ink, as the tool's errors are.
  await expect(said).toHaveCSS("color", "rgb(161, 70, 42)");
  await expect(page.locator("#dc-dns")).toContainText("CNAME");
  await expect(page.locator("#dc-https")).toHaveText(HTTP_ONLY);
});

Then("the domain card says nothing of CAA records", async ({ page }) => {
  await expect(page.locator("#dc-caa")).toBeHidden();
  expect(await page.locator("#dc-card").innerText()).not.toMatch(/CAA|Let's Encrypt/);
});

Then("the domain card warns of nothing and lists the CAA records for Let's Encrypt", async ({ page }) => {
  const card = page.locator("#dc-card");
  await expect(card.getByRole("heading", { name: "CAA for Let's Encrypt" })).toBeVisible();
  await expect(card.locator("#dc-caa li")).toHaveText(['0 issue "letsencrypt.org"', '0 issuewild "letsencrypt.org"']);
  expect(await card.innerText()).not.toContain("can't be served over HTTPS");
  await expect(card.locator("#dc-https")).toContainText("Weft issues certificates with Let's Encrypt");
});

Then("the domain summary they copy says so too, with no CAA line", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.locator("#dc-copy").click();
  await expect(page.locator("#dc-status")).toHaveText("Summary copied.");
  const lines = (await page.evaluate(() => navigator.clipboard.readText())).split("\n");
  expect(lines).toContain("www.shop.example can't be served over HTTPS.");
  expect(lines).toContain(HTTP_ONLY);
  expect(lines.filter((line) => line.startsWith("CAA:"))).toEqual([]);
});

Then(
  "the Dockerfile answer contains {string} and {string} with source {string}",
  async ({}, a: string, b: string, source: string) => {
    const { status, body } = JSON.parse(state.read) as {
      status: number;
      body: { source: string; dockerfile: string; next_config_snippet: string };
    };
    expect(status).toBe(200);
    expect(body.source).toBe(source);
    expect(body.dockerfile).toContain(a);
    expect(body.next_config_snippet).toContain(b);
  },
);

When("a visitor opens the Next.js Dockerfile tool on a desktop", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  await page.goto("/tools/nextjs-dockerfile?package_manager=pnpm&node_major=22");
  await expect(page.locator("#df-out")).toBeVisible({ timeout: 15_000 });
});

Then("the Dockerfile output is visible", async ({ page }) => {
  await expect(page.locator("#df-dockerfile")).toContainText("FROM node:");
});

When("they open the same Next.js Dockerfile URL on a phone", async ({ page }) => {
  const url = page.url();
  await page.setViewportSize(PHONE);
  await page.goto(url);
  await expect(page.locator("#df-out")).toBeVisible({ timeout: 15_000 });
});

When("a visitor opens {string} on a desktop", async ({ page }, path: string) => {
  await page.setViewportSize(DESKTOP);
  await page.goto(path);
});

Then("the badge page shows the SVG and Markdown snippet", async ({ page }) => {
  await expect(page.locator('img[alt="Deployed with Weft"]')).toBeVisible();
  await expect(page.getByText("Deployed with Weft](https://weft.sh/badge.svg)")).toBeVisible();
});
