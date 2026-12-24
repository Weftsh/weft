// Steps for specs/features/dashboard/ssh-keys.feature: rotating and revoking the SSH key Weft holds for a server, and
// installing with a one-time password (decision 0070), and saying that Weft keeps the key (decision 0251). "That server"
// is the one the scenario's last Given connected, or the one it connected with the form.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { startConfirming, typeAndConfirm } from "./confirm.ts";
import { advanced, asAgent, asOperator, heldByAField, reveal, test } from "./fixtures.ts";
import { connect, row, thatServer } from "./servers.ts";

const { Given, When, Then } = createBdd(test);

interface ServerView {
  readonly id: string;
  readonly ssh_key?: string;
  readonly keeps_ssh_key?: boolean;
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

const connectForm = (page: Page) => page.getByRole("form", { name: "Connect a server" });

/** Fills in the form that connects a server, and gives its one box, which nobody has touched yet. */
async function fillIn(page: Page, host: string, port: string, label: string) {
  await reveal(page, "Add a server");
  const form = connectForm(page);
  await form.getByRole("textbox", { name: "Host" }).fill(host);
  await advanced(form);
  await form.getByRole("textbox", { name: "Port" }).fill(port);
  const box = form.getByRole("checkbox", { name: label, exact: true });
  await expect(box).not.toBeChecked();
  await expect(box).toHaveAccessibleDescription(
    "Left off, Weft gives the key up once the server's agent has called in. Nothing routine needs it.",
  );
  return box;
}

When(
  "I fill in the server {string} on port {string}, and tick {string}",
  async ({ page }, host: string, port: string, label: string) => {
    const box = await fillIn(page, host, port, label);
    await box.click();
    await expect(box).toBeChecked();
  },
);

When(
  "I fill in the server {string} on port {string}, and leave {string} as it is",
  async ({ page }, host: string, port: string, label: string) => {
    await fillIn(page, host, port, label);
  },
);

When("I connect that server", async ({ page }) => {
  const answer = page.waitForResponse(
    (response) => response.request().method() === "POST" && new URL(response.url()).pathname === "/v1/servers",
  );
  await connectForm(page).getByRole("button", { name: "Connect the server" }).click();
  const answered = await answer;
  if (answered.ok()) keyed = ((await answered.json()) as ServerView).id;
});

When("that server's agent calls in, and I load the servers again", async ({ page, request }) => {
  await asAgent(request, "/v1/agent/claim", { server: keyedServer(), memory_mb: 128 });
  await page.reload();
  await expect(row(page, keyedServer())).toBeVisible();
});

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

// Nothing here can be installed over SSH, so the API's answer to one that worked is played.
When("I install Weft on that server over SSH, and it works", async ({ page }) => {
  const { id } = thatServer();
  keyed = id;
  const json = { id, system: "Ubuntu 24.04", arch: "x86_64", log: "Weft is installed", keeps_ssh_key: false };
  await page.route(`**/v1/servers/${id}/install`, async (route) => route.fulfill({ json }), { times: 1 });
  await row(page, id)
    .getByRole("button", { name: `Install over SSH on ${id}` })
    .click();
});

Then(
  "that server's command {string} is set as code, with no backticks around it",
  async ({ page }, command: string) => {
    const here = row(page, keyedServer());
    await expect(here.locator("code").filter({ hasText: `${command} ${keyedServer()}` })).toBeVisible();
    await expect(here).not.toContainText("`");
  },
);

Then("that server does not say {string}", async ({ page }, words: string) => {
  await expect(row(page, keyedServer())).not.toContainText(words);
});

Then("I can rotate or revoke that server's SSH key", async ({ page }) => {
  const id = keyedServer();
  for (const name of [`Rotate key for ${id}`, `Revoke the key for ${id}`]) {
    await expect(row(page, id).getByRole("button", { name })).toBeVisible();
  }
});

Then("the {string} form is still open, and says why", async ({ page }, name: string) => {
  await expect(page.getByRole("form", { name, exact: true }).getByRole("alert")).toContainText(/\S/);
});

Then("{string} is still ticked", async ({ page }, label: string) => {
  await expect(connectForm(page).getByRole("checkbox", { name: label, exact: true })).toBeChecked();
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

async function keeps(request: Parameters<typeof asOperator>[0], kept: boolean) {
  const servers = (await asOperator(request, "GET", "/v1/servers")) as ServerView[];
  expect(servers.find((server) => server.id === keyedServer())?.keeps_ssh_key).toBe(kept);
}

Then("the API says Weft keeps that server's SSH key", async ({ request }) => keeps(request, true));

Then("the API says Weft does not keep that server's SSH key", async ({ request }) => keeps(request, false));

Then("no field on the page holds {string}", async ({ page }, value: string) => {
  expect(await heldByAField(page, value)).toBe(false);
});

Then("nothing on the page says {string}", async ({ page }, words: string) => {
  expect(await page.content()).not.toContain(words);
});
