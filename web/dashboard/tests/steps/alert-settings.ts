// Steps for specs/features/dashboard/alerts-settings.feature: team uptime mail defaults on the Alerts tab
// (decision 0197) and a project's mute / recovery / delay / deploy-pause overrides on Settings.

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asOperator, reveal, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

interface AlertSettings {
  readonly downtime_alert_delay_seconds: number;
  readonly pause_alerts_during_deploy: boolean;
}

interface ProjectUptime {
  readonly uptime_alerts_enabled?: boolean;
  readonly uptime_recovery_alerts?: boolean;
  readonly downtime_alert_delay_seconds?: number;
  readonly pause_alerts_during_deploy?: boolean;
}

const settingsOf = async (request: APIRequestContext) =>
  (await asOperator(request, "GET", "/v1/alerts/settings")) as AlertSettings;

const projectOf = async (request: APIRequestContext, name: string) =>
  (await asOperator(request, "GET", `/v1/projects/${name}`)) as ProjectUptime;

const REFUSED = "the team's uptime mail defaults are not yours to read";

Given(
  /^the team's uptime mail waits (\d+) seconds, and deploys (do not )?pause it$/,
  async ({ request }, seconds: number, not?: string) => {
    await asOperator(request, "PUT", "/v1/alerts/settings", {
      downtime_alert_delay_seconds: String(seconds),
      pause_alerts_during_deploy: not ? "off" : "on",
    });
  },
);

Given("the team's uptime mail defaults are refused", async ({ page }) => {
  await page.route("**/v1/alerts/settings", (route) =>
    route.fulfill({ status: 403, json: { code: "forbidden", message: REFUSED } }),
  );
});

Then("the page says nothing of the refusal", async ({ page }) => {
  await expect(page.getByText(REFUSED)).toHaveCount(0);
});

async function teamForm(page: Page) {
  return page.getByRole("form", { name: "Uptime alert defaults" });
}

When(
  "I set the team's uptime alert delay to {string} with pause during deploys {string}",
  async ({ page }, delay: string, pause: string) => {
    const form = await teamForm(page);
    const custom = /^(\d+) minutes$/.exec(delay);
    const preset = ["2 minutes", "5 minutes", "10 minutes", "15 minutes"].includes(delay);
    if (preset) {
      await form.getByRole("radio", { name: delay }).click();
    } else if (custom) {
      await form.getByRole("radio", { name: "Custom…" }).click();
      await form.getByRole("textbox", { name: "Custom minutes" }).fill(custom[1] ?? "");
    } else {
      throw new Error(`unknown delay ${delay}`);
    }
    const box = form.getByRole("checkbox", { name: "Pause alerts during deploys and promotions" });
    const checked = await box.isChecked();
    if (pause === "on" && !checked) await box.check();
    if (pause === "off" && checked) await box.uncheck();
    await form.getByRole("button", { name: "Save uptime alert defaults" }).click();
  },
);

Then("the API's alert settings wait {int} seconds and pause during deploys", async ({ request }, seconds: number) => {
  const settings = await settingsOf(request);
  expect(settings.downtime_alert_delay_seconds).toBe(seconds);
  expect(settings.pause_alerts_during_deploy).toBe(true);
});

Then(
  "the API's alert settings wait {int} seconds and do not pause during deploys",
  async ({ request }, seconds: number) => {
    const settings = await settingsOf(request);
    expect(settings.downtime_alert_delay_seconds).toBe(seconds);
    expect(settings.pause_alerts_during_deploy).toBe(false);
  },
);

When("I mute uptime alerts", async ({ page }) => {
  await page.getByRole("button", { name: "Mute uptime alerts" }).click();
  await expect(page.getByRole("listitem", { name: "Uptime alerts" })).toContainText(
    "Off: production down and back up are not mailed.",
  );
});

When("I unmute uptime alerts", async ({ page }) => {
  await page.getByRole("button", { name: "Unmute uptime alerts" }).click();
  await expect(page.getByRole("listitem", { name: "Uptime alerts" })).toContainText(
    "On: production down and back up are mailed.",
  );
});

Then("the API says {string} has uptime alerts off", async ({ request }, name: string) => {
  expect((await projectOf(request, name)).uptime_alerts_enabled).toBe(false);
});

Then("the API says {string} has uptime alerts on", async ({ request }, name: string) => {
  expect((await projectOf(request, name)).uptime_alerts_enabled).not.toBe(false);
});

When("I turn off recovery emails", async ({ page }) => {
  await page.getByRole("button", { name: "Turn off recovery emails" }).click();
  await expect(page.getByRole("listitem", { name: "Recovery emails" })).toContainText(
    "Off: downs are mailed; recoveries are not.",
  );
});

Then("the API says {string} has recovery emails off", async ({ request }, name: string) => {
  expect((await projectOf(request, name)).uptime_recovery_alerts).toBe(false);
});

When("I set the project's downtime delay to {string}", async ({ page }, delay: string) => {
  await reveal(page, "Change the downtime delay");
  const form = page.getByRole("form", { name: "Downtime delay" });
  const custom = /^(\d+) minutes$/.exec(delay);
  if (delay === "Team default") {
    await form.getByRole("radio", { name: "Team default" }).click();
  } else if (["2 minutes", "5 minutes", "10 minutes", "15 minutes"].includes(delay)) {
    await form.getByRole("radio", { name: delay }).click();
  } else if (custom) {
    await form.getByRole("radio", { name: "Custom…" }).click();
    await form.getByRole("textbox", { name: "Custom minutes" }).fill(custom[1] ?? "");
  } else {
    throw new Error(`unknown delay ${delay}`);
  }
  await form.getByRole("button", { name: "Save downtime delay" }).click();
});

Then(
  "the API says {string} waits {int} seconds before downtime mail",
  async ({ request }, name: string, seconds: number) => {
    expect((await projectOf(request, name)).downtime_alert_delay_seconds).toBe(seconds);
  },
);

When("I set the project's pause during deploys to {string}", async ({ page }, value: string) => {
  await reveal(page, "Change pause during deploys");
  const form = page.getByRole("form", { name: "Pause during deploys" });
  const label = value === "default" ? "Team default" : value === "on" ? "Pause during deploys" : "Do not pause";
  await form.getByRole("radio", { name: label }).click();
  await form.getByRole("button", { name: "Save pause during deploys" }).click();
});

Then("the API says {string} does not pause alerts during deploys", async ({ request }, name: string) => {
  expect((await projectOf(request, name)).pause_alerts_during_deploy).toBe(false);
});

Then("the API says {string} inherits pause during deploys", async ({ request }, name: string) => {
  expect((await projectOf(request, name)).pause_alerts_during_deploy).toBeUndefined();
});
