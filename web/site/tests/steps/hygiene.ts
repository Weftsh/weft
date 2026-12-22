// /server-hygiene (specs/features/site/pages.feature): what it shows of a server is what the API and the CLI say of one.

import { expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { HYGIENE_SAMPLE } from "../../src/content-hygiene";
import { Then } from "./common";

interface Schema {
  required: string[];
  properties: Record<string, { type?: string | string[] }>;
}

const contract = JSON.parse(
  readFileSync(fileURLToPath(new URL("../../../../docs/openapi.json", import.meta.url)), "utf8"),
) as { components: { schemas: { HygieneView: Schema } } };
const { required, properties } = contract.components.schemas.HygieneView;

Then("its sample of a server's hygiene is one the API could answer", async ({ page }) => {
  const shown = JSON.parse(await page.locator("figure.hygiene-report pre").innerText()) as Record<string, unknown>;
  expect(shown).toEqual(HYGIENE_SAMPLE);
  // `summary` is not in the contract's `required`, as an older control plane leaves it out; this one always says it.
  for (const field of [...required, "summary"]) expect(Object.keys(shown)).toContain(field);
  for (const [field, value] of Object.entries(shown)) {
    expect(Object.keys(properties)).toContain(field);
    const kind = typeof value === "number" ? "integer" : typeof value;
    expect([properties[field]?.type].flat(), `${field} is ${JSON.stringify(value)}`).toContain(kind);
  }
});

Then("its terminal prints the line {string} prints of that sample", async ({ page }, command: string) => {
  const terminal = page.locator("figure.hygiene-term");
  const asked = terminal.locator(".commands span");
  await expect(asked).toHaveText(command);
  // The prompt is drawn before the command, so it is not copied with it.
  expect(await asked.evaluate((line) => getComputedStyle(line, "::before").content)).toBe('"$ "');
  await expect(terminal).toContainText(`hygiene ${HYGIENE_SAMPLE.standing}: ${HYGIENE_SAMPLE.summary}`);
});
