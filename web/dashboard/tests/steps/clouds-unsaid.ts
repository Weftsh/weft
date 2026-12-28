// Steps for specs/features/dashboard/clouds.feature: a server whose create lost its answer, whose machine the cloud may
// still make, beside those of clouds.ts.

import { expect } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { unsaid } from "../scenario-clouds.ts";
import { cloudForm, connectAs, hetzner, token } from "./clouds.ts";
import { asOperator, test } from "./fixtures.ts";

const { Given, Then } = createBdd(test);

let lost = "";

// The answer to its create is lost, and its machine is then removed at the stand-in, so that no token's list has it.
Given(
  "the team has a Hetzner account in {string} that has not said whether it made a server",
  async ({ request, noClouds }, region: string) => {
    await noClouds();
    await connectAs(request, region);
    const atHetzner = async (method: string, path: string, data?: unknown) => {
      const headers = { authorization: `Bearer ${token}` };
      const response = await request.fetch(`${process.env.WEFT_TEST_HETZNER}${path}`, { method, headers, data });
      expect(response.ok(), `${method} ${path} at the stand-in`).toBe(true);
      return (await response.json()) as unknown;
    };
    await atHetzner("POST", "/stand-in/next", { create: "lost" });
    await asOperator(request, "POST", "/v1/clouds/hetzner/servers", {}, [503]);
    lost = (await hetzner(request))?.servers[0] ?? "";
    unsaid(lost);
    const { servers } = (await atHetzner("GET", "/v1/servers")) as { servers: { id: number }[] };
    expect(servers).toHaveLength(1);
    for (const { id } of servers) await atHetzner("DELETE", `/v1/servers/${id}`);
  },
);

Then("the cloud form says to try again once Hetzner has said whether it made the server", async ({ page }) => {
  await expect(cloudForm(page).getByRole("alert")).toContainText(
    new RegExp(`hetzner has not said yet whether it made ${lost}: try again in \\d+ min`),
  );
});

// The form is itself again, so whatever it offers after a refusal is there by now.
Then("it does not offer to connect all the same", async ({ page }) => {
  await expect(cloudForm(page).getByRole("button", { name: "Connect the account" })).toBeEnabled();
  await expect(page.getByRole("button", { name: /^Connect all the same/ })).toHaveCount(0);
});
