// Steps for specs/features/dashboard/browser-agents.feature: an agent that drives a browser of its own, as
// agent-browser does (decision 0165). It reads the page's accessibility tree again until the control it wants is
// there, picks it by its role and its name alone, and acts on that one: no selector, no test id, nothing a person
// would not read off the page.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { controls, type Control } from "./agent-reading.ts";
import { asOperator, test } from "./fixtures.ts";

const { When } = createBdd(test);

type Role = Parameters<Page["getByRole"]>[0];

/** The one control an agent reading the page would pick for `role` and `name`, once the page shows it. */
async function pick(page: Page, role: string, name: string) {
  let seen: Control[] = [];
  await expect
    .poll(
      async () => {
        seen = await controls(page);
        return seen.filter((c) => c.role === role && c.name === name).length;
      },
      { message: `a ${role} "${name}" among what the agent was shown` },
    )
    .toBeGreaterThan(0);
  const found = seen.filter((c) => c.role === role && c.name === name);
  const places = new Set(found.map((c) => c.url ?? ""));
  expect(places.size, `the agent was shown ${found.length} of ${role} "${name}"`).toBe(1);
  return page.getByRole(role as Role, { name, exact: true }).first();
}

When(
  "a browser agent reading the page fills the {word} {string} with {string}",
  async ({ page }, role: string, name: string, text: string) => {
    await (await pick(page, role, name)).fill(text);
  },
);

When("a browser agent reading the page presses the {word} {string}", async ({ page }, role: string, name: string) => {
  await (await pick(page, role, name)).click();
});

// The agent is asked for one deployment by its id, as the CLI and the API name it, and finds its button by that.
When(
  "a browser agent reading the page promotes the deployment of {string} before the newest",
  async ({ page, request }, project: string) => {
    const listed = (await asOperator(request, "GET", `/v1/projects/${project}/deployments`)) as Array<{ id: string }>;
    const before = listed[1];
    if (!before) throw new Error(`${project} has no deployment before its newest`);
    const button = (await controls(page)).find((c) => c.role === "button" && c.name.endsWith(` ${before.id}`));
    expect(button?.name, `a button that names ${before.id}`).toMatch(/^Promote /);
    await (await pick(page, "button", button?.name ?? "")).click();
  },
);
