// Steps for specs/features/dashboard/metrics.feature: a project's metrics. Minutes are sent as a server's agent
// sends them (`POST /v1/agent/metrics`), each for a deployment of the project, as the control plane keeps only those.

import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { asAgent, asOperator, buildEverything, SERVER, test } from "./fixtures.ts";

const { Given, When, Then } = createBdd(test);

const MINUTE_MS = 60_000;
/** As often as the page reads again, in milliseconds (`src/metrics.tsx`). */
const EVERY_MS = 20_000;

/** The minute `back` minutes before the one in progress began. */
const minutesAgo = (back: number) => Math.floor(Date.now() / MINUTE_MS) * MINUTE_MS - back * MINUTE_MS;

interface Counts {
  readonly requests: number;
  readonly serverErrors?: number;
  readonly clientErrors?: number;
  readonly p95Ms?: number;
  /** The fullest instance and what it was held to, in megabytes: none from an agent of the release before. */
  readonly fullest?: { readonly used_mb: number; readonly limit_mb: number };
  /** The branch whose newest deployment did it: main, which production serves, unless said. */
  readonly branch?: string;
}

/** The project `name`, with a ready deployment of the branch, as the server's agent sending `counts` for the minute `at`. */
async function count(request: APIRequestContext, name: string, at: number, counts: Counts): Promise<void> {
  await asOperator(request, "POST", "/v1/projects", { name, repo: "acme/metrics" }, [409]);
  const project = (await asOperator(request, "GET", `/v1/projects/${name}`)) as { id: string };
  const { branch = "main" } = counts;
  const listed = (await asOperator(request, "GET", `/v1/projects/${name}/deployments`)) as {
    id: string;
    branch: string;
  }[];
  let newest: { id: string } | undefined = listed.find((deployment) => deployment.branch === branch);
  if (!newest) {
    newest = (await asOperator(request, "POST", `/v1/projects/${name}/deployments`, { branch })) as {
      id: string;
    };
    await buildEverything(request);
  }
  const { serverErrors = 0, clientErrors = 0, p95Ms = 8 } = counts;
  const totals = {
    requests: counts.requests,
    ok: counts.requests - serverErrors - clientErrors,
    redirects: 0,
    client_errors: clientErrors,
    server_errors: serverErrors,
    p50_us: 900,
    p95_us: p95Ms * 1_000,
    bytes_out: counts.requests * 2_048,
    cpu_ms: 120,
    memory_mb: 84,
    ...(counts.fullest ? { fullest: counts.fullest } : {}),
  };
  await asAgent(request, "/v1/agent/metrics", {
    server: SERVER,
    minutes: [{ project: project.id, revision: newest.id, minute: at, totals }],
  });
}

/** The figure under `label`. */
const figure = (page: Page, label: string) => page.locator(`dt:text-is("${label}") + dd`);

/** What stands under the figure of `label`. */
const noteUnder = (page: Page, label: string) => page.locator(`dt:text-is("${label}") + dd + dd`);

Given(
  "the server counted {int} requests to {string} a minute ago, {int} answered 500 and {int} answered 404, the slowest in {int} ms",
  async ({ request }, requests: number, name: string, serverErrors: number, clientErrors: number, p95Ms: number) => {
    await count(request, name, minutesAgo(1), { requests, serverErrors, clientErrors, p95Ms });
  },
);

Given(
  "the server counted {int} requests to {string} a minute ago",
  async ({ request }, requests: number, name: string) => {
    await count(request, name, minutesAgo(1), { requests });
  },
);

Given(
  "the server counted {int} requests to {string} three hours ago",
  async ({ request }, requests: number, name: string) => {
    await count(request, name, minutesAgo(180), { requests });
  },
);

Given(
  "the server found {string}'s fullest production instance at {int} of {int} MB a minute ago",
  async ({ request }, name: string, used_mb: number, limit_mb: number) => {
    await count(request, name, minutesAgo(1), { requests: 5, fullest: { used_mb, limit_mb } });
  },
);

Given(
  "the server found {string}'s fullest preview at {int} of {int} MB a minute ago",
  async ({ request }, name: string, used_mb: number, limit_mb: number) => {
    await count(request, name, minutesAgo(1), { requests: 5, fullest: { used_mb, limit_mb }, branch: "login" });
  },
);

Then("under {string} the figures note {string}", async ({ page }, label: string, note: string) => {
  await expect(noteUnder(page, label)).toHaveText(note);
  await expect(noteUnder(page, label)).not.toHaveClass(/text-busy/);
});

Then("under {string} the figures warn {string}", async ({ page }, label: string, note: string) => {
  await expect(noteUnder(page, label)).toHaveText(note);
  await expect(noteUnder(page, label)).toHaveClass(/text-busy/);
});

Then("the figures say {string} of CPU", async ({ page }, used: string) => {
  await expect(figure(page, "CPU")).toHaveText(used);
});

Given("the page's timers run as the scenario says", async ({ page }) => {
  await page.clock.install();
});

When(
  "the server counts {int} requests to {string} this minute",
  async ({ request }, requests: number, name: string) => {
    await count(request, name, minutesAgo(0), { requests });
  },
);

When("I look back over {string}", async ({ page }, label: string) => {
  await page.getByRole("navigation", { name: "How far back" }).getByRole("link", { name: label }).click();
  await expect(page.getByRole("link", { name: label })).toHaveAttribute("aria-current", "page");
});

When("I open every minute's table", async ({ page }) => {
  await page.getByText("Every minute", { exact: true }).click();
});

Then("the figures say {string} requests", async ({ page }, requests: string) => {
  await expect(figure(page, "Requests")).toHaveText(requests);
});

Then("after a reload the figures still say {string} requests", async ({ page }, requests: string) => {
  await page.reload();
  await expect(figure(page, "Requests")).toHaveText(requests);
});

Then("once the page reads again the figures say {string} requests", async ({ page }, requests: string) => {
  await page.clock.runFor(EVERY_MS + 100);
  await expect(figure(page, "Requests")).toHaveText(requests);
});

Then(
  "the figures say {string} requests, {string} server errors and {string} for the slowest minute",
  async ({ page }, requests: string, errors: string, slowest: string) => {
    await expect(figure(page, "Requests")).toHaveText(requests);
    await expect(figure(page, "Server errors")).toHaveText(errors);
    await expect(figure(page, "Slowest minute, p95")).toHaveText(slowest);
  },
);

Then(
  "every minute's table shows a minute of {int} requests, {int} of them 4xx and {int} 5xx",
  async ({ page }, requests: number, clientErrors: number, serverErrors: number) => {
    await page.getByText("Every minute", { exact: true }).click();
    const newest = page
      .getByRole("region", { name: /'s minutes$/ })
      .getByRole("row")
      .nth(1);
    // What `count` sent beside the counts: 2 KB a request, 120 ms of CPU and 84 MB.
    const sent = `${(requests * 2).toString()} KB`;
    await expect(newest.getByRole("cell")).toHaveText([
      `${requests}`,
      `${clientErrors}`,
      `${serverErrors}`,
      "42 ms",
      sent,
      "120 ms",
      "84 MB",
    ]);
  },
);
