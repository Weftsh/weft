// Steps for how much memory a project's apps get (specs/features/dashboard/settings.feature, decision 0257): set on its
// Settings tab, under the line "Memory", and read back from the API.

import { expect, type Page } from "@playwright/test";
import type { Memory } from "@weft/sdk";
import { createBdd, type DataTable } from "playwright-bdd";

import { drawnAsLines } from "./drain.ts";
import { asAgent, asOperator, MEMORY_MB, report, reveal, SERVER, test, type Claimed } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const memoryForm = async (page: Page) => {
  await reveal(page, "Change the memory");
  return page.getByRole("form", { name: "Memory" });
};

/** What the page asked of `projects.update`, one body a request. */
const updates = new WeakMap<Page, unknown[]>();

Given(
  "{string} has a ready deployment of {string} on a server whose agent is from before memory settings",
  async ({ request }, name: string, branch: string) => {
    await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch });
    const hello = { server: SERVER, memory_mb: MEMORY_MB };
    const { job } = (await asAgent(request, "/v1/agent/claim", hello)) as { job?: Claimed };
    if (!job) throw new Error("the server was given nothing to build");
    await report(request, job, { succeeded: true, commit: "a".repeat(40) });
  },
);

// The test server alone builds here, so that both apps are held, by a server each, is put into what the control plane
// answers.
Given(
  "production of {string} is on {string} and its previews on {string}, whose agents are both from before memory settings",
  async ({ page }, name: string, production: string, previews: string) => {
    await page.route(`**/v1/projects/${name}`, async (route) => {
      const response = await route.fetch();
      // Asked for before the person signs in, it is refused.
      if (!response.ok()) return route.fulfill({ response });
      const project = (await response.json()) as { memory: Memory };
      const memory: Memory = {
        production: { ...project.memory.production, older_agent: production },
        previews: { ...project.memory.previews, older_agent: previews },
      };
      return route.fulfill({ response, json: { ...project, memory } });
    });
  },
);

When("I set the memory of {word} to {string} and save", async ({ page }, environment: string, memory: string) => {
  const sent: unknown[] = [];
  updates.set(page, sent);
  page.on("request", (asked) => {
    if (asked.method() === "PUT") sent.push(asked.postDataJSON());
  });
  const form = await memoryForm(page);
  await form.getByRole("textbox", { name: environment, exact: true }).fill(memory);
  await form.getByRole("button", { name: "Save the memory" }).click();
});

When("I save the memory as it is, by keyboard", async ({ page }) => {
  const form = await memoryForm(page);
  await form.getByRole("textbox", { name: "Production" }).focus();
  await page.keyboard.press("Tab");
  await expect(form.getByRole("textbox", { name: "Previews" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(form.getByRole("button", { name: "Save the memory" })).toBeFocused();
  await page.keyboard.press("Enter");
});

Then("the page asked for {string} alone, once", async ({ page }, body: string) => {
  expect(updates.get(page)).toEqual([JSON.parse(body)]);
});

Then("the memory of {word} still holds {string}", async ({ page }, environment: string, memory: string) => {
  const field = (await memoryForm(page)).getByRole("textbox", { name: environment, exact: true });
  await expect(field).toHaveValue(memory);
});

Then("a screen reader is told {string}", async ({ page }, words: string) => {
  await expect((await memoryForm(page)).getByRole("status")).toHaveText(words);
});

Then(
  "under the memory line it says these, each on a line of its own, at desktop and phone widths:",
  async ({ page }, table: DataTable) => {
    const lines = table.raw().map(([line]) => line ?? "");
    const said = page.getByRole("listitem", { name: "Memory" }).locator("p").filter({ hasText: lines[0] });
    await drawnAsLines(page, said, lines);
  },
);

Then(
  "the API says {string} gives production {string} and previews {string}",
  async ({ request }, name: string, production: string, previews: string) => {
    const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as {
      memory?: Record<"production" | "previews", { setting: string }>;
    };
    expect(project.memory).toMatchObject({ production: { setting: production }, previews: { setting: previews } });
  },
);
