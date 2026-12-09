// Steps for specs/features/dashboard/programs.feature: `weft login` signed in from a real browser, its page's policy
// and all (decisions 0013 and 0120). The CLI is played by a listener on this computer (`program`); the token it is
// handed is checked against the API and never printed.

import { randomBytes } from "node:crypto";

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { URL, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

/** The state the CLI made for this sign-in, as `weft login` makes one: what it checks the answer against. */
let made = "";

Given("the CLI is waiting on this computer for its sign-in", async ({ program }) => {
  expect(program.heard).toEqual([]);
  made = randomBytes(16).toString("hex");
});

When("I open the CLI's sign-in page and sign in with GitHub as {string}", async ({ page, program }, login: string) => {
  await page.goto(`/v1/auth/cli?port=${program.port}&state=${made}`);
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Sign in the CLI" })).toBeVisible();
});

Then("the CLI is handed a token that works as octocat", async ({ program, request }) => {
  await expect.poll(() => program.heard.length, { message: "requests the CLI heard" }).toBe(1);
  const [heard] = program.heard;
  expect(heard?.get("state"), "the state the CLI made").toBe(made);
  const token = heard?.get("token") ?? "";
  expect(token, "a token").not.toBe("");
  const me = await request.get(`${URL}/v1/me`, { headers: { authorization: `Bearer ${token}` } });
  expect(me.status(), "GET /v1/me with the token").toBe(200);
  expect(((await me.json()) as { login?: string }).login).toBe("octocat");
});
