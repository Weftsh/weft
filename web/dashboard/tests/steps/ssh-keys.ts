// Steps for specs/features/dashboard/ssh-keys.feature: rotating and revoking the SSH key Weft holds for a server, and
// installing with a one-time password (decision 0070). "That server" is the one the scenario's last Given connected.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { startConfirming, typeAndConfirm } from "./confirm.ts";
import { asAgent, asOperator, heldByAField, test } from "./fixtures.ts";
import { connect, row, thatServer } from "./servers.ts";

const { Given, When, Then } = createBdd(test);

interface ServerView {
  readonly id: string;
  readonly ssh_key?: string;
}

/** The server the Given connected first, which the second Given of the axe scenario replaces as "that server". */
let keyed: string | undefined;
const keyedServer = (): string => keyed ?? thatServer().id;

Given(
  "the team connected the server {string} on port {string}, and its agent has called in",
  async ({ request }, host: string, port: string) => {
    await connect(request, host, port);
    keyed = thatServer().id;
    // Calling for work is how an agent says it is there, which installs the server; with so little memory it is given none.
    await asAgent(request, "/v1/agent/claim", {
      server: keyed,
      memory_mb: 128,
    });
  },
);

Given("the team revoked that server's SSH key", async ({ request }) => {
  await asOperator(request, "POST", `/v1/servers/${keyedServer()}/revoke-key`);
});

When("I rotate that server's SSH key", async ({ page }) => {
  const id = keyedServer();
  await row(page, id)
    .getByRole("button", { name: `Rotate key for ${id}` })
    .click();
});

When("I make a new SSH key for that server", async ({ page }) => {
  const id = keyedServer();
  await row(page, id)
    .getByRole("button", { name: `Make a new key for ${id}` })
    .click();
});

When("I revoke that server's SSH key", async ({ page }) => {
  const id = keyedServer();
  await startConfirming(page, "Revoke", id, `Revoke the key for ${id}`);
  await typeAndConfirm(page, "Revoke", id, "Revoke key");
});

When("I open the password form for that server", async ({ page }) => {
  const { id } = thatServer();
  await row(page, id).getByRole("button", { name: "Use a password instead" }).click();
  await expect(
    row(page, id).getByRole("form", {
      name: `Install on ${id} with a password`,
    }),
  ).toBeVisible();
});

export async function installWithPassword(page: Page, password: string): Promise<void> {
  const { id } = thatServer();
  await row(page, id).getByRole("button", { name: "Use a password instead" }).click();
  const form = row(page, id).getByRole("form", {
    name: `Install on ${id} with a password`,
  });
  await form.getByLabel("root's password on the server").fill(password);
  await form.getByRole("button", { name: "Install with the password" }).click();
  // Emptied the moment it is sent, before Weft has answered.
  await expect(form.getByLabel("root's password on the server")).toHaveValue("");
}

When("I install Weft on that server with the password {string}", async ({ page }, password: string) => {
  await installWithPassword(page, password);
});

Then("that server says {string}", async ({ page }, words: string) => {
  await expect(row(page, keyedServer()).getByText(words)).toBeVisible();
});

Then("I am told Weft could not reach that server", async ({ page }) => {
  const id = keyedServer();
  await expect(row(page, id).getByRole("alert")).toContainText(id, {
    timeout: 30_000,
  });
  await expect(row(page, id).getByText(/^Rotated /)).toHaveCount(0);
});

Then("I am told Weft holds no SSH key for that server now", async ({ page }) => {
  const id = keyedServer();
  const said = row(page, id)
    .getByRole("status")
    .filter({ hasText: `Weft holds no SSH key for ${id} now.` });
  await expect(said).toBeVisible({ timeout: 30_000 });
});

Then("I see the line to remove from that server's authorized_keys, as a command to copy", async ({ page }) => {
  const id = keyedServer();
  const figure = row(page, id).getByRole("figure").filter({ hasText: "authorized_keys" });
  await expect(figure.locator("pre")).toHaveText(new RegExp(`^ssh-ed25519 \\S+ weft@${id}$`));
  await expect(figure.getByRole("button", { name: "Copy" })).toBeVisible();
});

Then("I see the command that adds that server's new key", async ({ page }) => {
  const id = keyedServer();
  await expect(
    row(page, id)
      .getByRole("status")
      .filter({ hasText: `Made a new SSH key for ${id}.` }),
  ).toBeVisible({
    timeout: 30_000,
  });
  const command = row(page, id).locator("pre").filter({ hasText: ">> ~/.ssh/authorized_keys" });
  await expect(command).toContainText(`ssh -p 1 root@127.0.0.1 "mkdir -p ~/.ssh && echo 'ssh-ed25519 `);
  await expect(command).toContainText(` weft@${id}'`);
});

Then("the API says that server's SSH key is {string}", async ({ request }, state: string) => {
  const servers = (await asOperator(request, "GET", "/v1/servers")) as ServerView[];
  expect(servers.find((server) => server.id === keyedServer())?.ssh_key).toBe(state);
});

Then("no field on the page holds {string}", async ({ page }, value: string) => {
  expect(await heldByAField(page, value)).toBe(false);
});

Then("nothing on the page says {string}", async ({ page }, words: string) => {
  expect(await page.content()).not.toContain(words);
});
