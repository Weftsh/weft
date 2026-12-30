// Steps for draining a server from the dashboard (decision 0071): an app placed on a server of the scenario's own,
// moved to the test server, `srv_browser`, as each agent says what it reached. The move goes to srv_browser so that
// no server the scenario made is left with room for later scenarios' apps: the one drained takes none.

import { createHash } from "node:crypto";

import { type APIRequestContext, expect, type Locator, type Page } from "@playwright/test";
import type { Outputs, ServerDrained } from "@weft/sdk";
import { createBdd, type DataTable } from "playwright-bdd";

import { startConfirming, staysShutUntilTyped, typeAndConfirm } from "./confirm.ts";
import { MEMORY_MB, SERVER, SERVER_ADDRESS, asAgent, asOperator, test } from "./fixtures.ts";
import { row } from "./servers.ts";

const { Given, When, Then } = createBdd(test);

/** More than the test server has free, so the scenario's app is placed on the server it drains. */
const ROOMIEST_MB = 4 * MEMORY_MB;
const DRAINED_ADDRESS = "203.0.113.31";
const DESKTOP = { width: 1280, height: 800 };
const PHONE = { width: 375, height: 844 };

interface Listed {
  readonly id: string;
  readonly moving?: readonly { readonly id: string; readonly app: string }[];
}

interface Upload {
  readonly id: string;
  readonly url: string;
}

/** `project`'s production, deployed by `deploy` (which says what the build reports), runs on `server`. */
async function runsOn(
  request: APIRequestContext,
  project: string,
  server: string,
  deploy: () => Promise<{ commit?: string }>,
): Promise<void> {
  // The test server must already be online so the drain has somewhere to move the app: a scenario starts without any.
  await asAgent(request, "/v1/agent/claim", {
    server: SERVER,
    memory_mb: MEMORY_MB,
    address: SERVER_ADDRESS,
  });
  const hello = { server, memory_mb: ROOMIEST_MB, address: DRAINED_ADDRESS };
  await asAgent(request, "/v1/agent/claim", hello);
  await asOperator(request, "POST", "/v1/projects", { name: project, repo: `acme/${project}` });
  const built = await deploy();
  const { job } = (await asAgent(request, "/v1/agent/claim", hello)) as { job?: { id: string } };
  if (!job) throw new Error(`${server} was given no build of ${project}`);
  await asAgent(request, `/v1/agent/jobs/${job.id}/report`, { server, succeeded: true, ...built });
}

Given(
  "{string} runs on the server {string}, which has more room than any other",
  async ({ request }, project: string, server: string) => {
    await runsOn(request, project, server, async () => {
      await asOperator(request, "POST", `/v1/projects/${project}/deployments`);
      return { commit: "d".repeat(40) };
    });
  },
);

Given("{string} runs on the server {string}, deployed from a folder", async ({ request }, project: string, server) => {
  await runsOn(request, project, server, async () => {
    const archive = Buffer.from("a folder, packed");
    const sha256 = createHash("sha256").update(archive).digest("hex");
    const asked = { bytes: archive.length, sha256 };
    const upload = (await asOperator(request, "POST", `/v1/projects/${project}/uploads`, asked)) as Upload;
    const headers = { authorization: `Bearer ${process.env.WEFT_TEST_TOKEN}` };
    const sent = await request.put(`${process.env.WEFT_TEST_URL}${upload.url}`, { headers, data: archive });
    if (!sent.ok()) throw new Error(`PUT ${upload.url} answered ${sent.status()}: ${await sent.text()}`);
    await asOperator(request, "POST", `/v1/projects/${project}/deployments`, { upload: upload.id });
    return {};
  });
  // Its app stays on it: it says it has room for that one alone, so no later scenario's app is placed there.
  await asAgent(request, "/v1/agent/claim", { server, memory_mb: 512, address: DRAINED_ADDRESS });
});

Given("the team drained {string}", async ({ request }, id: string) => {
  await asOperator(request, "POST", `/v1/servers/${id}/drain`);
});

// No service runs here, so its name is put into what the control plane answers.
Given("a drain of {string} leaves the service {string} on it", async ({ page }, id: string, service: string) => {
  await page.route(`**/v1/servers/${id}/drain`, async (route) => {
    const response = await route.fetch();
    if (!response.ok()) return route.fulfill({ response });
    const done = (await response.json()) as ServerDrained;
    await route.fulfill({ response, json: { ...done, services: [service] } });
  });
});

// No bucket is connected and no domain forwarded here, so both are put into what the control plane answers.
Given(
  "removing {string} leaves the bucket's key {string} to rotate, and {string} to point at {string}",
  async ({ page }, id: string, key: string, domain: string, value: string) => {
    const advice = `${id} could read the key ${key}: make a new one, then delete it`;
    const records = [{ type: "A", name: "@", zone: domain, value }];
    await page.route(`**/v1/servers/${id}/remove`, async (route) => {
      const response = await route.fetch();
      if (!response.ok()) return route.fulfill({ response });
      const done = (await response.json()) as Outputs["servers.remove"];
      const bucket_key = { bucket: "acme-weft", access_key_id: key, advice };
      const repoint = [{ domain, url: `https://${domain}`, records }];
      await route.fulfill({ response, json: { ...done, bucket_key, repoint } });
    });
  },
);

/** `said`, as it is drawn at desktop and phone widths, is these `lines` and no other. */
export async function drawnAsLines(page: Page, said: Locator, lines: readonly string[]): Promise<void> {
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size);
    // `innerText` has a line break only where the page shows one.
    await expect.poll(async () => (await said.innerText()).split("\n"), `at ${size.width}px`).toEqual(lines);
  }
}

Then(
  "the page says these, each on a line of its own, at desktop and phone widths:",
  async ({ page }, table: DataTable) => {
    const lines = table.raw().map(([line]) => line ?? "");
    const note = page.getByRole("status").filter({ hasText: lines[0] ?? "" });
    await drawnAsLines(page, note, lines);
  },
);

When("I stop draining {string}", async ({ page }, id: string) => {
  await row(page, id)
    .getByRole("button", { name: `Stop draining ${id}` })
    .click();
});

Then("the server {string} is {string}", async ({ page }, id: string, status: string) => {
  // The page reads the list again after a change, and every 5 s.
  await expect(row(page, id).getByText(status, { exact: true })).toBeVisible({ timeout: 10_000 });
});

When("I start draining {string}", async ({ page }, id: string) => {
  await startConfirming(page, "Drain", id);
});

Then("the drain dialog names {string} as an app that will move", async ({ page }, app: string) => {
  const open = page.getByRole("alertdialog");
  await expect(open.getByText("Apps that will move")).toBeVisible();
  await expect(open.getByText(app, { exact: true })).toBeVisible();
  await expect(open.getByText("What draining does")).toBeVisible();
});

Then("draining stays shut until {string} is typed", async ({ page }, id: string) => {
  await staysShutUntilTyped(page, "Drain", id);
});

Then("the drain dialog says {string}", async ({ page }, words: string) => {
  // In both places: what draining does, and what is confirmed.
  await expect(page.getByRole("alertdialog").getByText(words)).toHaveCount(2);
});

When("I type {string} and drain it, which is refused", async ({ page }, id: string) => {
  const open = page.getByRole("alertdialog");
  await open.getByLabel(`Type ${id} to confirm`).fill(id);
  await open.getByRole("button", { name: `Drain ${id}` }).click();
});

Then("the drain dialog's refusal says {string}", async ({ page }, words: string) => {
  await expect(page.getByRole("alertdialog").getByRole("alert")).toHaveText(words);
});

When("I type {string} and drain it", async ({ page }, id: string) => {
  await typeAndConfirm(page, "Drain", id);
});

Then(
  "the servers {string} and {string} each say {string}",
  async ({ page }, from: string, to: string, words: string) => {
    // The page reads the list again every 5 s, so a move an agent just reported shows within the next read.
    for (const id of [from, to]) {
      const moves = row(page, id).getByRole("list", { name: `Moves on ${id}` });
      await expect(moves).toHaveText(words, { timeout: 10_000 });
    }
  },
);

When(
  "the test server says it staged {string}, {string} that it stopped it, and the test server that it runs it",
  async ({ request }, app: string, from: string) => {
    const servers = (await asOperator(request, "GET", "/v1/servers")) as Listed[];
    const move = servers.find((s) => s.id === from)?.moving?.find((m) => m.app === app);
    if (!move) throw new Error(`no move of ${app} off ${from}`);
    const says = async (server: string, reached: string) => {
      const where =
        server === SERVER
          ? { memory_mb: MEMORY_MB, address: SERVER_ADDRESS }
          : { memory_mb: ROOMIEST_MB, address: DRAINED_ADDRESS };
      await asAgent(request, "/v1/agent/claim", { server, ...where, moves: [{ id: move.id, reached }] });
    };
    await says(SERVER, "staged");
    await says(from, "stopped");
    await says(SERVER, "running");
  },
);

// A draining server takes no new apps: it never says it runs nothing "yet", nor offers to change what it takes.
Then("the server {string} runs nothing, and says nothing of what it takes", async ({ page }, id: string) => {
  const server = row(page, id);
  await expect(server.getByText("Runs nothing", { exact: true })).toBeVisible({ timeout: 10_000 });
  await expect(server.getByText(/^Takes /)).toHaveCount(0);
  await expect(server.getByRole("button", { name: `Change what ${id} takes` })).toHaveCount(0);
});
