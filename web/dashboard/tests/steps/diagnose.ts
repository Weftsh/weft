// Steps for Diagnose on the servers page (decision 0081): the bundle the API answers for a server, saved by the
// browser as a file named for the server and the day, with no token in it.

import { readFile } from "node:fs/promises";

import { expect, type Download } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, holdsAToken, test } from "./fixtures.ts";
import { row } from "./servers.ts";

const { When, Then } = createBdd(test);

interface Diagnosis {
  readonly made_at: number;
  readonly control_plane: string;
  readonly server: { readonly id: string; readonly add_key?: string };
  readonly agent?: { readonly version: string };
  readonly apps: readonly unknown[];
  readonly activity: readonly unknown[];
}

/** What the browser saved, by scenario: Playwright hands each download once. */
const saved = new WeakMap<object, Download>();

When("I diagnose {string}", async ({ page }, id: string) => {
  const download = page.waitForEvent("download");
  await row(page, id)
    .getByRole("button", { name: `Diagnose ${id}` })
    .click();
  saved.set(page, await download);
});

Then(
  "a file named for {string} and the day is saved, holding the API's diagnosis of it and no token",
  async ({ page, request }, id: string) => {
    const download = saved.get(page);
    if (!download) throw new Error("nothing was saved");
    expect(download.suggestedFilename()).toMatch(new RegExp(`^weft-${id}-\\d{4}-\\d{2}-\\d{2}\\.json$`));
    const text = await readFile(await download.path(), "utf8");
    const file = JSON.parse(text) as Diagnosis;
    const api = (await asOperator(request, "GET", `/v1/servers/${id}/diagnose`)) as Diagnosis;
    expect(file.server.id).toBe(id);
    expect(file.server.add_key).toBeUndefined();
    expect(file.agent?.version).toBe(api.agent?.version);
    expect(file.control_plane).toBe(api.control_plane);
    expect(Object.keys(file).sort()).toEqual(Object.keys(api).sort());
    const day = new Date(file.made_at).toISOString().slice(0, 10);
    expect(download.suggestedFilename()).toBe(`weft-${id}-${day}.json`);
    expect(holdsAToken(text)).toBe(false);
  },
);

Then(
  "the server {string} says the file was saved, to send to support, and that nothing in it is secret",
  async ({ page }, id: string) => {
    const said = row(page, id).getByRole("status");
    await expect(said).toContainText(`Saved weft-${id}-`);
    await expect(said).toContainText("Send it to support: nothing in it is secret.");
  },
);
