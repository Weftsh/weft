// Steps for specs/features/dashboard/programs.feature: `weft login` and an MCP client signed in from a real browser,
// their pages' policies and all (decisions 0013, 0120 and 0161). Each program is played by a listener on this computer
// (`program`); the token or code it is handed is checked against the API and never printed.

import { createHash, randomBytes } from "node:crypto";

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

/** The MCP client's sign-in, as an MCP client makes it: what it registered as, and what it proves its code with. */
let client = { id: "", redirect: "", resource: "", verifier: "", state: "" };

Given("an MCP client is waiting on this computer for its sign-in", async ({ program, request }) => {
  const found = await request.get(`${URL}/.well-known/oauth-protected-resource/v1/mcp`);
  expect(found.status(), "the MCP endpoint's metadata").toBe(200);
  const { resource } = (await found.json()) as { resource: string };
  const redirect = `http://127.0.0.1:${program.port}/callback`;
  const registered = await request.post(`${URL}/oauth/register`, {
    data: { client_name: "A scenario's MCP client", redirect_uris: [redirect] },
  });
  expect(registered.status(), "the registration").toBe(201);
  const { client_id: id } = (await registered.json()) as { client_id: string };
  client = {
    id,
    redirect,
    resource,
    verifier: randomBytes(32).toString("base64url"),
    state: randomBytes(16).toString("hex"),
  };
});

When("I open the MCP client's sign-in page and sign in with GitHub as {string}", async ({ page }, login: string) => {
  const challenge = createHash("sha256").update(client.verifier).digest("base64url");
  const asked = new URLSearchParams({
    response_type: "code",
    client_id: client.id,
    redirect_uri: client.redirect,
    code_challenge: challenge,
    code_challenge_method: "S256",
    state: client.state,
    resource: client.resource,
  });
  await page.goto(`/oauth/authorize?${asked.toString()}`);
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Let a program in" })).toBeVisible();
});

Then("the page names the MCP client and octocat", async ({ page }) => {
  await expect(page.locator("strong", { hasText: "A scenario's MCP client" })).toBeVisible();
  await expect(page.locator("strong", { hasText: "octocat" })).toBeVisible();
});

Then(
  "the MCP client exchanges the code it is handed for a token whose {string} tool says octocat",
  async ({ program, request }, tool: string) => {
    await expect.poll(() => program.heard.length, { message: "requests the MCP client heard" }).toBe(1);
    const [heard] = program.heard;
    expect(heard?.get("state"), "the state the MCP client made").toBe(client.state);
    const exchanged = await request.post(`${URL}/oauth/token`, {
      form: {
        grant_type: "authorization_code",
        code: heard?.get("code") ?? "",
        redirect_uri: client.redirect,
        client_id: client.id,
        code_verifier: client.verifier,
        resource: client.resource,
      },
    });
    expect(exchanged.status(), "the exchange").toBe(200);
    const { access_token: token } = (await exchanged.json()) as { access_token: string };
    const called = await request.post(`${URL}/v1/mcp`, {
      headers: { authorization: `Bearer ${token}`, accept: "application/json, text/event-stream" },
      data: { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: tool, arguments: {} } },
    });
    expect(called.status(), "the tool call").toBe(200);
    const { result } = (await called.json()) as { result: { isError: boolean; content: { text: string }[] } };
    expect(result.isError, "the tool's answer").toBe(false);
    expect(result.content[0]?.text).toContain("octocat");
  },
);
