// Steps for specs/features/dashboard/agents.feature: the browser's AI agent, through a stand-in for WebMCP that
// keeps the tools the page registers and calls them as an agent would.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface Said {
  readonly ok?: boolean;
  readonly error?: { readonly message: string } | string;
}

/** What the agent has been told so far in this scenario, newest last. */
const told = new WeakMap<Page, unknown[]>();

async function tool(page: Page, name: string, input: unknown): Promise<unknown> {
  const answer = await page.evaluate(
    async ([name, input]) => {
      const tools = (window as unknown as { weftTools?: Record<string, { execute: (i: unknown) => unknown }> })
        .weftTools;
      const found = tools?.[name as string];
      if (!found) throw new Error(`the page registered no ${name as string} tool`);
      return JSON.parse(JSON.stringify(await found.execute(input))) as unknown;
    },
    [name, input] as const,
  );
  told.set(page, [...(told.get(page) ?? []), answer]);
  return answer;
}

const act = (page: Page, steps: readonly unknown[]) => tool(page, "act", { steps });
const last = (page: Page) => (told.get(page) ?? []).at(-1) as Said | undefined;
const message = (said?: Said) => (typeof said?.error === "string" ? said.error : (said?.error?.message ?? ""));

Given("a browser that offers WebMCP", async ({ page }) => {
  await page.addInitScript(() => {
    const tools: Record<string, unknown> = {};
    (window as unknown as { weftTools: typeof tools }).weftTools = tools;
    Object.defineProperty(document, "modelContext", {
      value: {
        registerTool: (definition: { name: string }) => {
          tools[definition.name] = definition;
          return Promise.resolve();
        },
      },
    });
  });
});

When(
  "the browser's agent sets {string} to {string} and {string} to {string}, then presses {string}",
  async ({ page }, a: string, first: string, b: string, second: string, button: string) => {
    await expect
      .poll(() => page.evaluate(() => Object.keys((window as { weftTools?: object }).weftTools ?? {})))
      .toContain("act");
    await act(page, [
      { ref: a, action: "setValue", args: [first] },
      { ref: b, action: "setValue", args: [second] },
      { ref: button, action: "press" },
    ]);
  },
);

When("the browser's agent sets {string} to {string}", async ({ page }, field: string, value: string) => {
  await expect
    .poll(() => page.evaluate(() => Object.keys((window as { weftTools?: object }).weftTools ?? {})))
    .toContain("act");
  await act(page, [{ ref: field, action: "setValue", args: [value] }]);
});

When("the browser's agent tries to remove {string}", async ({ page }, name: string) => {
  await expect
    .poll(() => page.evaluate(() => Object.keys((window as { weftTools?: object }).weftTools ?? {})))
    .toContain("act");
  await act(page, [
    { ref: `Remove ${name}`, action: "press" },
    { ref: `Type ${name} to confirm`, action: "setValue", args: [name] },
    { ref: "dialog", action: "press", args: [`Remove ${name}`] },
  ]);
});

When("the browser's agent tries to add {string} to the team", async ({ page }, login: string) => {
  await expect
    .poll(() => page.evaluate(() => Object.keys((window as { weftTools?: object }).weftTools ?? {})))
    .toContain("act");
  await expect(page.getByRole("button", { name: "Add a member" })).toHaveAttribute("aria-expanded", "false");
  await act(page, [
    { ref: "Add a member", action: "press" },
    { ref: "GitHub login", action: "setValue", args: [login] },
  ]);
  await act(page, [await pressing(page, "Add")]);
});

/** A press of the control named exactly `label`, by its reference: a longer name that holds it is another's. */
async function pressing(page: Page, label: string) {
  const components = (await tool(page, "snapshot", {})) as { label?: string; ref: string }[];
  return { ref: components.find((c) => c.label === label)?.ref, action: "press" };
}

When("the browser's agent asks to deploy the branch {string}", async ({ page }, branch: string) => {
  const form = page.getByRole("form", { name: "Deploy" });
  if (!(await form.isVisible())) await act(page, [{ ref: "Deploy a branch", action: "press" }]);
  await expect(form).toBeVisible();
  // Another branch first, in the same call: the press is judged by the branch the field ends on.
  await act(page, [
    { ref: "Branch", action: "setValue", args: ["feat/first"] },
    { ref: "Branch", action: "setValue", args: [branch] },
    await pressing(page, "Deploy"),
  ]);
});

Then(
  "the API has {int} deployments of {string} and {int} of {string} on {string}",
  async ({ request }, some: number, first: string, others: number, second: string, name: string) => {
    const made = async () => {
      const all = await asOperator(request, "GET", `/v1/projects/${name}/deployments`);
      const branches = (all as { branch: string }[]).map((d) => d.branch);
      return [first, second].map((branch) => branches.filter((b) => b === branch).length);
    };
    await expect.poll(made, { message: `${name}'s deployments of ${first} and ${second}` }).toEqual([some, others]);
  },
);

When("the browser's agent presses {string}", async ({ page }, button: string) => {
  await expect
    .poll(() => page.evaluate(() => Object.keys((window as { weftTools?: object }).weftTools ?? {})))
    .toContain("act");
  await act(page, [{ ref: button, action: "press" }]);
});

Then("the agent's call succeeded", async ({ page }) => {
  expect(last(page)?.ok, message(last(page))).toBe(true);
});

Then("the agent is told a person must do it", async ({ page }) => {
  expect(last(page)?.ok).toBe(false);
  expect(message(last(page))).toContain("Needs a person");
});

// A press on the page sends the save and is done before its answer, so this waits for the API to have it.
Then("the API has a variable {string} on {string}", async ({ request }, key: string, name: string) => {
  const names = async () => {
    const list = (await asOperator(request, "GET", `/v1/projects/${name}/env`)) as { variables: { name: string }[] };
    return list.variables.map((v) => v.name);
  };
  await expect.poll(names, { message: `${key} among ${name}'s variables` }).toContain(key);
});

Then("nothing the agent is told holds {string}", async ({ page }, secret: string) => {
  await tool(page, "snapshot", {});
  await tool(page, "query", { closed: true });
  expect(JSON.stringify(told.get(page))).not.toContain(secret);
});

Then("the agent reads the field {string} as {string}", async ({ page }, label: string, value: string) => {
  const components = (await tool(page, "snapshot", {})) as { label?: string; value?: unknown }[];
  expect(components.find((c) => c.label === label)?.value).toBe(value);
});

Then("the page loaded no code for a browser's agent", async ({ page }) => {
  const scripts = await page.evaluate(() =>
    performance
      .getEntriesByType("resource")
      .map((e) => e.name)
      .filter((n) => n.endsWith(".js")),
  );
  const bodies = await Promise.all(scripts.map(async (src) => (await page.request.get(src)).text()));
  // The bridge's tool descriptions are in its code and nowhere else.
  expect(bodies.some((body) => body.includes("untrustedContentHint"))).toBe(false);
  expect(scripts.length).toBeGreaterThan(0);
});
