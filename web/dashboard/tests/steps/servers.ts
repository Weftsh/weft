// Steps for specs/features/dashboard/servers.feature: the team's servers, connecting one over SSH, installing
// Weft on it, and what each takes. "That server" is the one the scenario's Given connected through the API.

import { expect, type Page } from "@playwright/test";
import { createBdd } from "playwright-bdd";

import { minutesPass } from "../page-clock.ts";
import { URL, advanced, asAgent, asOperator, reveal, test } from "./fixtures.ts";
import { ownToken } from "./own-token.ts";

const { Given, When, Then } = createBdd(test);

interface Connected {
  readonly id: string;
  readonly add_key: string;
}

interface ServerView {
  readonly id: string;
  readonly status: string;
  readonly labels?: readonly string[];
}

// Scenarios run one at a time (workers: 1), so the server a Given connected can wait here for its Then.
let connected: Connected | undefined;

export function thatServer(): Connected {
  if (!connected) throw new Error("no server was connected in this scenario's Given");
  return connected;
}

export const row = (page: Page, name: string) =>
  page.getByRole("list", { name: "Servers" }).getByRole("listitem", { name });

export async function connect(
  request: Parameters<typeof asOperator>[0],
  host: string,
  port?: string,
  user?: string,
): Promise<void> {
  connected = (await asOperator(request, "POST", "/v1/servers", {
    host,
    ...(port ? { port } : {}),
    ...(user ? { user } : {}),
  })) as Connected;
}

Given("the team connected the server {string}", async ({ request }, host: string) => {
  await connect(request, host);
});

Given("the team connected the server {string} on port {string}", async ({ request }, host: string, port: string) => {
  await connect(request, host, port);
});

Given(
  "the team connected the server {string} as {string} on port {string}",
  async ({ request }, host: string, user: string, port: string) => {
    await connect(request, host, port, user);
  },
);

Given("a server {string} with {int} MB has called in", async ({ request }, server: string, memory: number) => {
  // Calling for work is how an agent says it is there; with so little memory it is given none.
  await asAgent(request, "/v1/agent/claim", { server, memory_mb: memory });
});

When("I open the servers signed in as {string}", async ({ page }, login: string) => {
  await page.goto("/servers/");
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("link", { name: "Servers", exact: true })).toHaveAttribute("aria-current", "page");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

When("I open the form that adds a server", async ({ page }) => {
  await reveal(page, "Add a server");
});

When("I choose servers Weft makes in my cloud", async ({ page }) => {
  await page.getByRole("radio", { name: "Servers Weft makes in your cloud" }).click();
  await expect(page.getByRole("form", { name: "Connect a cloud account" })).toBeVisible();
});

When(
  "I connect the server {string} as {string} on port {string}",
  async ({ page }, host: string, user: string, port: string) => {
    await reveal(page, "Add a server");
    const form = page.getByRole("form", { name: "Connect a server" });
    await form.getByRole("textbox", { name: "Host" }).fill(host);
    await advanced(form);
    await form.getByRole("textbox", { name: "User" }).fill(user);
    await form.getByRole("textbox", { name: "Port" }).fill(port);
    await form.getByRole("button", { name: "Connect the server" }).click();
  },
);

When("I copy the command that adds that server's key", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const server = row(page, thatServer().id);
  await server.getByRole("button", { name: "Copy the command that adds" }).click();
  await expect(server.getByText("Copied.")).toBeVisible();
});

/** The command that installs `id`, once its row shows it. */
const installCommand = (page: Page, id: string) =>
  row(page, id)
    .getByRole("figure")
    .filter({ hasText: `weft servers install-script ${id}` });

When("I ask for the command that installs that server", async ({ page }) => {
  const { id } = thatServer();
  const asked: string[] = [];
  page.on("request", (request) => asked.push(new globalThis.URL(request.url()).pathname));
  const button = row(page, id).getByRole("button", { name: `Show the install command for ${id}` });
  await button.click();
  await expect(installCommand(page, id)).toBeVisible();
  await expect(button).toHaveCount(0);
  expect(asked.filter((path) => path.includes(id))).toEqual([]);
});

// The control plane's answer to an install, held so a step can see the page while Weft tries; every step that reads
// the answer lets it go first, so nothing waits on a step a scenario left out.
let answer: (() => void) | undefined;
export const letTheAnswerGo = () => answer?.();

export async function holdTheAnswer(page: Page): Promise<void> {
  const held = new Promise<void>((resolve) => (answer = resolve));
  const install = `**/v1/servers/${thatServer().id}/install`;
  await page.route(install, async (route) => held.then(() => route.continue()), { times: 1 });
}

export async function installOverSsh(page: Page): Promise<void> {
  const { id } = thatServer();
  await holdTheAnswer(page);
  await row(page, id)
    .getByRole("button", { name: `Install over SSH on ${id}` })
    .click();
}

When("I install Weft on that server over SSH", async ({ page }) => {
  await installOverSsh(page);
});

Then(
  "its install button says {string} while Weft tries, and cannot be pressed again",
  async ({ page }, words: string) => {
    const { id } = thatServer();
    // Its name says what it shows, which changes while Weft tries.
    const button = row(page, id).getByRole("button", { name: new RegExp(`^(Installing…|Install over SSH) on ${id}$`) });
    await expect(button).toHaveText(words);
    await expect(button).toHaveAttribute("aria-busy", "true");
    await expect(button).toHaveAttribute("aria-disabled", "true");
    letTheAnswerGo();
    await expect(button).toHaveText("Install over SSH", { timeout: 30_000 });
  },
);

/** Opens what a server takes, which its row folds into one line until asked. */
async function changeTakes(page: Page, id: string) {
  await row(page, id)
    .getByRole("button", { name: `Change what ${id} takes` })
    .click();
  // The form's code loads when it is first asked for: wait for it, or its checkboxes are not there to list.
  const form = row(page, id).getByRole("form", { name: `What ${id} takes` });
  await expect(form.getByRole("checkbox").first()).toBeVisible();
  return form;
}

When("I open what {string} takes", async ({ page }, id: string) => {
  await changeTakes(page, id);
});

Then("what {string} takes is folded away again", async ({ page }, id: string) => {
  await expect(row(page, id).getByRole("form", { name: `What ${id} takes` })).toHaveCount(0);
  await expect(row(page, id).getByRole("button", { name: `Change what ${id} takes` })).toBeVisible();
});

When(
  "I set {string} to take only {string} and {string}",
  async ({ page }, id: string, first: string, second: string) => {
    const form = await changeTakes(page, id);
    for (const kind of ["Production apps", "Previews", "Builds"]) {
      const box = form.getByRole("checkbox", { name: kind });
      if ((await box.isChecked()) !== [first, second].includes(kind)) await box.click();
    }
    await form.getByRole("button", { name: `Save what ${id} takes` }).click();
  },
);

When("I set {string} to take nothing", async ({ page }, id: string) => {
  const form = await changeTakes(page, id);
  for (const box of await form.getByRole("checkbox").all()) {
    if (await box.isChecked()) await box.click();
  }
  await form.getByRole("button", { name: `Save what ${id} takes` }).click();
});

Then("the command that adds Weft's key over {string} is on the page once", async ({ page }, ssh: string) => {
  const command = page.locator("pre").filter({ hasText: `${ssh} "mkdir -p ~/.ssh && echo 'ssh-ed25519 ` });
  await expect(command).toHaveCount(1);
  await expect(command).toContainText(">> ~/.ssh/authorized_keys");
});

Then(
  "the server at {string} is listed as {string}, with the command that adds its key",
  async ({ page }, host: string, status: string) => {
    const server = page.getByRole("list", { name: "Servers" }).getByRole("listitem").filter({ hasText: host });
    await expect(server.getByText(status, { exact: true })).toBeVisible();
    await expect(server.locator("pre")).toContainText(">> ~/.ssh/authorized_keys");
  },
);

Then("the clipboard holds the command the API gives for that server", async ({ page }) => {
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(thatServer().add_key);
});

Then("the page does not show the command that installs that server", async ({ page }) => {
  const { id } = thatServer();
  await expect(row(page, id).getByRole("button", { name: `Show the install command for ${id}` })).toBeVisible();
  await expect(page.getByText("weft servers install-script")).toHaveCount(0);
});

Then("the command installs that server over {string}", async ({ page }, ssh: string) => {
  const { id } = thatServer();
  const command = installCommand(page, id);
  await expect(command.locator("pre")).toHaveText(`weft servers install-script ${id} | ${ssh}`);
  await expect(command.getByRole("button", { name: `Copy the command that installs Weft on ${id}` })).toBeVisible();
});

Then("above it I read {string}, with {string} as code", async ({ page }, words: string, code: string) => {
  const caption = installCommand(page, thatServer().id).locator("figcaption");
  await expect(caption).toHaveText(words.replaceAll("`", ""));
  await expect(caption.locator("code")).toHaveText(code);
});

// An install key (decision 0180): wse1.<team>.<server>.<stamp>.<signature>, which the script sets as WEFT_AGENT_TOKEN.
Then("the page holds no install key", async ({ page }) => {
  const html = await page.content();
  expect(html).not.toContain("wse1.");
  expect(html).not.toContain("WEFT_AGENT_TOKEN");
});

Then("a token of my own is given that server's install script by the API", async ({ page, request }) => {
  const { id } = thatServer();
  const answer = await request.get(`${URL}/v1/servers/${id}/install-script`, {
    headers: { authorization: `Bearer ${await ownToken(page, request)}` },
  });
  expect(answer.status(), "GET the install script with a member's token").toBe(200);
  const { script } = (await answer.json()) as { script: string };
  // Whether it holds this server's key, without printing the key where it does not.
  const itsKey = new RegExp(`WEFT_AGENT_TOKEN=wse1\\.[a-z0-9_]+\\.${id}\\.`);
  expect(itsKey.test(script), "it holds the server's key").toBe(true);
});

Then("I am told why Weft could not install it", async ({ page }) => {
  letTheAnswerGo();
  await expect(row(page, thatServer().id).getByRole("alert")).toContainText(/\S/, { timeout: 30_000 });
});

Then("I am still told why Weft could not install it", async ({ page }) => {
  const server = row(page, thatServer().id);
  await expect(installCommand(page, thatServer().id)).toBeVisible();
  await expect(server.getByRole("alert")).toHaveCount(1);
});

Then("that server is still {string}", async ({ page }, status: string) => {
  await expect(row(page, thatServer().id).getByText(status, { exact: true })).toBeVisible();
});

Then("the server {string} is {string}, running {string}", async ({ page }, id: string, status: string, app: string) => {
  const server = row(page, id);
  await expect(server.getByText(status, { exact: true })).toBeVisible();
  await expect(server.getByRole("link", { name: app, exact: true })).toBeVisible();
});

Then(
  "the server {string} shows how much of its {word} MB its apps set aside",
  async ({ page }, id: string, total: string) => {
    await expect(row(page, id)).toContainText(new RegExp(`[\\d,]+ MB of ${total} MB set aside`));
  },
);

Then("the API says {string} takes {string}", async ({ request }, id: string, labels: string) => {
  const servers = (await asOperator(request, "GET", "/v1/servers")) as ServerView[];
  expect(servers.find((server) => server.id === id)?.labels?.join(", ")).toBe(labels);
});

Then("the server {string} says {string}", async ({ page }, id: string, words: string) => {
  await expect(row(page, id).getByText(words)).toBeVisible();
});

Then(
  "what removing it said shows {string} as code, as the API wrote it between backticks",
  async ({ page }, text: string) => {
    const said = page.getByRole("status").filter({ hasText: "Removed " });
    await expect(said.locator("code", { hasText: text })).toBeVisible();
    await expect(said).not.toContainText("`");
  },
);

Then("the server {string} is no longer listed", async ({ page }, id: string) => {
  await expect(row(page, id)).toHaveCount(0);
});

Then("the API lists {string} as {string}", async ({ request }, id: string, status: string) => {
  const servers = (await asOperator(request, "GET", "/v1/servers")) as ServerView[];
  expect(servers.find((server) => server.id === id)?.status).toBe(status);
});

/** Where a row says when its server was last heard of, after `what`: "last called", "connected". */
const heard = (page: Page, id: string, what: string) => row(page, id).getByText(new RegExp(`^${what} `));

async function saysHowLongAgo(page: Page, id: string, what: string): Promise<void> {
  await expect(heard(page, id, what)).toHaveText(/ (just now|.+ ago)$/);
}

/** The row gives a time of day, and still the same one three minutes on. Just after midnight it has its day too. */
async function saysTheTime(page: Page, id: string, what: string): Promise<void> {
  const said = heard(page, id, what);
  await expect(said).toHaveText(new RegExp(`^${what} at (\\w{3} \\d+ \\w+ )?\\d\\d:\\d\\d$`));
  const time = (await said.innerText()).slice(-5);
  await minutesPass(page, 3);
  await expect(said).toHaveText(new RegExp(`^${what} at .*${time}$`));
}

Then("the server {string} says how long ago it {string}", async ({ page }, id: string, what: string) =>
  saysHowLongAgo(page, id, what),
);

Then("that server says how long ago it {string}", async ({ page }, what: string) =>
  saysHowLongAgo(page, thatServer().id, what),
);

Then(
  "the server {string} says at what time it {string}, however long no list comes",
  async ({ page }, id: string, what: string) => saysTheTime(page, id, what),
);

Then(
  "that server says at what time it {string}, however long no list comes, and its timer stands still",
  async ({ page }, what: string) => {
    const { id } = thatServer();
    const timer = row(page, id).locator("[data-elapsed]");
    const before = await timer.innerText();
    await saysTheTime(page, id, what);
    await expect(timer).toHaveText(before);
  },
);
