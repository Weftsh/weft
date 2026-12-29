// /server-hygiene (specs/features/site/pages.feature): what it shows of a server is what the API and the CLI say of one.

import { expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { Then } from "./common";

interface Property {
  type?: string | string[];
  oneOf?: { type?: string; $ref?: string }[];
}
interface Schema {
  required: string[];
  properties: Record<string, Property>;
}

const contract = JSON.parse(
  readFileSync(fileURLToPath(new URL("../../../../docs/openapi.json", import.meta.url)), "utf8"),
) as { components: { schemas: Record<string, Schema> } };

/** Holds what the page shows to the schema called `name`, and what is an object in it to the one it refers to. */
const holds = (shown: Record<string, unknown>, name: string) => {
  const { required = [], properties = {} } = contract.components.schemas[name] ?? {};
  expect(Object.keys(properties), `${name} is in the contract`).not.toHaveLength(0);
  for (const field of required) expect(Object.keys(shown)).toContain(field);
  for (const [field, value] of Object.entries(shown)) {
    expect(Object.keys(properties)).toContain(field);
    const refers = properties[field]?.oneOf
      ?.find((one) => one.$ref)
      ?.$ref?.split("/")
      .pop();
    if (refers) {
      holds(value as Record<string, unknown>, refers);
      continue;
    }
    const kind = typeof value === "number" ? "integer" : typeof value;
    expect([properties[field]?.type].flat(), `${field} is ${JSON.stringify(value)}`).toContain(kind);
  }
};

/** The report as the page shows it: what its second terminal printed, below the command. */
const shownReport = async (page: Page) => {
  const printed = page.locator("section[aria-labelledby=seen-title] figure.transcript .log p");
  return JSON.parse((await printed.allTextContents()).join("")) as Record<string, unknown>;
};

Then("its report of a server's hygiene is one the API could answer", async ({ page }) => {
  const shown = await shownReport(page);
  // `summary` is not in the contract's `required`, as an older control plane leaves it out; this one always says it. Nor is
  // `disk`, which an older agent leaves out: today's reads it on every server.
  for (const field of ["summary", "disk"]) expect(Object.keys(shown)).toContain(field);
  holds(shown, "HygieneView");
});

Then("its terminal prints the line {string} prints of that report", async ({ page }, command: string) => {
  const { standing, summary } = await shownReport(page);
  const terminal = page.locator(".hero figure.transcript");
  const asked = terminal.locator(".commands span");
  await expect(asked).toHaveText(command);
  // The prompt is drawn before the command, so it is not copied with it.
  expect(await asked.evaluate((line) => getComputedStyle(line, "::before").content)).toBe('"$ "');
  await expect(terminal).toContainText(`hygiene ${String(standing)}: ${String(summary)}`);
});

Then("it lists each check with what it reads and what Weft says of it", async ({ page }) => {
  const rows = await page
    .locator("table.checks tbody tr")
    .evaluateAll((all) => all.map((tr) => [...tr.children].map((cell) => cell.textContent?.trim() ?? "")));
  expect(rows).toHaveLength(8);
  for (const row of rows) expect(row.filter(Boolean), row[0]).toHaveLength(3);
});
