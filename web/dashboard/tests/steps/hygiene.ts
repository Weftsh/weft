// Steps for Server Hygiene & Patch Status (decision 0212): a scenario's server reports posture through
// the agent API (`POST /v1/agent/hygiene`).

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asAgent, SERVER, test } from "./fixtures.ts";
import { row } from "./servers.ts";

const { Given, Then } = createBdd(test);

Given(
  "the server {string} reports {int} pending security updates and reboot required",
  async ({ request }, server: string, security: number) => {
    await asAgent(request, "/v1/agent/hygiene", {
      server: server === "the test server" ? SERVER : server,
      hygiene: {
        security_updates_pending: security,
        updates_pending: security + 1,
        reboot_required: true,
        unattended_upgrades: "active",
        ssh_password_auth: false,
        firewall_active: true,
        tls_cert_expires_in_days: 60,
        agent_version: "0.1.0",
        runtime_version: "0.1.0",
      },
    });
  },
);

Then("the server {string} shows Server Hygiene & Patch Status needing attention", async ({ page }, server: string) => {
  const id = server === "the test server" ? SERVER : server;
  const card = row(page, id)
    .getByRole("region", { name: "Server Hygiene & Patch Status" })
    .or(row(page, id).locator('[aria-label="Server Hygiene & Patch Status"]'));
  await expect(card).toBeVisible();
  await expect(card.getByText("attention", { exact: true })).toBeVisible();
  await expect(card.getByText(/security update/)).toBeVisible();
  await expect(card.getByText(/reboot required/)).toBeVisible();
  await expect(page.getByText(/You own your servers' security/)).toBeVisible();
});

Then("what the hygiene checks are worth is said once, under the list", async ({ page }) => {
  await expect(page.getByText(/You own your server/)).toHaveCount(1);
  await expect(page.getByRole("list", { name: "Servers" }).getByText(/not 0-day protection/)).toHaveCount(0);
});
