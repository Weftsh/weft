// The lints that keep the page's frame from hiding what is too wide for it, a long word from being told not to wrap,
// a refusal from squeezing the text beside it, a button from keeping one name while its words change, a page from reading itself again on a timer of its own, a scenario from
// firing every timer of minutes in turn, a step from a clock the page's timers do not follow or
// from looking what is in view on a page it reloaded or at a page that is not drawn yet, a form from starting from an answer that may be old,
// and what is said of several things from running together in one paragraph
// (eslint.config.mjs): on the text that made each necessary, and on what they must leave alone.

import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { ESLint } from "eslint";

const web = fileURLToPath(new URL(".", import.meta.url));
const eslint = new ESLint({ cwd: web });

/** What the lint's rules on how something is written say of `text`, as `file`. */
async function saidOf(text, file) {
  const [result] = await eslint.lintText(text, { filePath: join(web, file) });
  return (result?.messages ?? []).filter((m) => m.ruleId === "no-restricted-syntax").map((m) => m.message);
}

/** What the lint says of `element`, drawn by `file`, one of the dashboard's if none is named. */
const said = (element, file = "dashboard/src/session.tsx") =>
  saidOf(`export const Frame = ({ wide }: { wide: string }) => ${element};\n`, file);

test("the frame of a page may not hide what is too wide for it", async () => {
  for (const element of [
    '<main className="mx-auto max-w-5xl overflow-x-clip px-4 py-8">{wide}</main>',
    '<main className="overflow-x-hidden">{wide}</main>',
    '<body className="min-h-dvh sm:overflow-x-hidden">{wide}</body>',
    '<html className="overflow-hidden">{wide}</html>',
    "<main className={`overflow-x-clip ${wide}`}>{wide}</main>",
    '<main className={wide ? "overflow-clip" : ""}>{wide}</main>',
  ]) {
    const [message, ...more] = await said(element);
    assert.match(message ?? "", /hides from the scenarios what is too wide.*make the content fit/i, element);
    assert.deepEqual(more, [], element);
  }
});

test("what scrolls or is cut off inside the page is left alone", async () => {
  for (const element of [
    '<main className="mx-auto max-w-5xl px-4 py-8">{wide}</main>',
    '<main className="overflow-x-auto">{wide}</main>',
    '<main><p className="overflow-hidden text-ellipsis">{wide}</p></main>',
    '<nav className="overflow-x-clip">{wide}</nav>',
  ]) {
    assert.deepEqual(await said(element), [], element);
  }
});

test("nothing switches the page's own wrapping off again", async () => {
  for (const [element, file] of [
    ['<p className="break-words text-muted-foreground">{wide}</p>', "dashboard/src/webhooks.tsx"],
    ['<li className="break-words">{wide}</li>', "dashboard/src/import-vercel.tsx"],
    ['<div className="grid min-w-0 grid-cols-1 gap-1 break-words">{wide}</div>', "dashboard/src/deployments.tsx"],
    ["<p className={`sm:break-words ${wide}`}>{wide}</p>", "dashboard/src/plan.tsx"],
    ['<p className="break-words">{wide}</p>', "ui/src/notice.tsx"],
  ]) {
    const [message, ...more] = await said(element, file);
    assert.match(message ?? "", /overflow-wrap: anywhere.*wrap-break-word/i, element);
    assert.deepEqual(more, [], element);
  }
});

test("a narrow column may keep its ordinary words whole", async () => {
  for (const element of [
    '<table className="wrap-break-word">{wide}</table>',
    '<p className="break-all">{wide}</p>',
    '<p className="wrap-anywhere">{wide}</p>',
  ]) {
    assert.deepEqual(await said(element), [], element);
  }
});

test("a box beside text may not refuse to give way to it", async () => {
  for (const element of [
    '<div className="shrink-0"><CloudflareInFront name={wide} on={false} onChanged={reload} /></div>',
    '<div className="grid sm:shrink-0">{wide}</div>',
    "<div className={`shrink-0 ${wide}`}>{wide}</div>",
  ]) {
    const [message, ...more] = await said(element, "dashboard/src/domains.tsx");
    assert.match(message ?? "", /squeezes the text beside it.*fit-content/i, element);
    assert.deepEqual(more, [], element);
  }
});

test("what is always short may keep its width", async () => {
  for (const element of [
    '<span className="size-2.5 shrink-0 rounded-full" />',
    '<time className="shrink-0 text-xs">{wide}</time>',
    '<div className="min-w-0 shrink">{wide}</div>',
  ]) {
    assert.deepEqual(await said(element), [], element);
  }
});

test("a button whose words change may not keep one name", async () => {
  for (const [element, file] of [
    ['<Button aria-label="Save build settings">{pending ? "Saving…" : "Save"}</Button>', "dashboard/src/freeze.tsx"],
    [
      "<Button aria-label={`Change what ${server.id} takes`}>{changing ? `Done` : `Change`}</Button>",
      "dashboard/src/server-row.tsx",
    ],
    [
      '<Button aria-label={`Diagnose ${id}`}>{(state) => (state.pending ? "Diagnosing…" : "Diagnose")}</Button>',
      "dashboard/src/diagnose-server.tsx",
    ],
    [
      '<Setting change={{ words: kept ? "Change bucket" : "Choose a bucket", name: `Choose where ${name} is backed up` }} />',
      "dashboard/src/marketplace-service-card.tsx",
    ],
    ['<Button aria-label={`Copy ${what}`}><b>{copied ? "Copied" : "Copy"}</b></Button>', "ui/src/command.tsx"],
  ]) {
    const [message, ...more] = await said(element, file);
    assert.match(message ?? "", /words change.*name does not.*same condition/i, element);
    assert.deepEqual(more, [], element);
  }
});

test("a button whose name follows its words, or whose words stay, is left alone", async () => {
  for (const element of [
    '<Button aria-label={pending ? "Saving… build settings" : "Save build settings"}>{pending ? "Saving…" : "Save"}</Button>',
    '<Button aria-label={`${pending ? "Saving…" : "Save"} ${label}`}>{pending ? "Saving…" : "Save"}</Button>',
    '<Button>{pending ? "Saving…" : "Save"}</Button>',
    "<Button aria-label={`${power} ${hook.url}`}>{power}</Button>",
    '<Button aria-label="Close"><Cross className={wide ? "size-4" : "size-3"} />Close</Button>',
    '<Button aria-label="Close">{wide ? <Cross /> : null}Close</Button>',
    '<Setting change={{ words: "Change", name: "Change the rate limit" }} />',
    '<Setting change={{ words: kept ? "Change" : "Choose" }} />',
    "<Setting change={{ words, name: `${words} for ${name}` }} />",
    '<li aria-label="shop">{pending ? "Saving…" : "Saved"}</li>',
  ]) {
    assert.deepEqual(await said(element), [], element);
  }
});

test("a page may not read itself again on a timer of its own", async () => {
  for (const [line, file] of [
    ["const next = setTimeout(reload, 3000);", "dashboard/src/projects-page.tsx"],
    ["const next = setTimeout(reload, building ? 2000 : 30_000);", "dashboard/src/deployments.tsx"],
    ["if (to.moving_over ?? to.switching) setTimeout(reload, 3000);", "dashboard/src/deployments.tsx"],
    ["window.setTimeout(reload, 3000);", "dashboard/src/deployments.tsx"],
    ["const timer = setInterval(() => servers.reload(), 5000);", "dashboard/src/servers-page.tsx"],
    ["window.setInterval(() => void list.reload(), 5000);", "dashboard/src/use-list.ts"],
  ]) {
    const [message, ...more] = await saidOf(`${line}\n`, file);
    assert.match(message ?? "", /timer on `reload`.*late answer.*refusal.*third argument/i, line);
    assert.deepEqual(more, [], line);
  }
});

test("a timer that reads nothing again is left alone", async () => {
  for (const [line, file] of [
    ["setTimeout(() => setCopied(false), 2000);", "dashboard/src/referrals.tsx"],
    ["const every = setInterval(() => setNow(Date.now()), everyMs);", "dashboard/src/use-now.ts"],
    ["list.reload();", "dashboard/src/domains.tsx"],
  ]) {
    assert.deepEqual(await saidOf(`${line}\n`, file), [], line);
  }
});

test("a scenario passes minutes a minute at a time, never by each timer in them", async () => {
  const steps = "dashboard/tests/steps/slow-reads.ts";
  for (const passing of ["3 * 60_000", "180_000", "2 * MINUTE_MS"]) {
    assert.equal((await saidOf(`await page.clock.runFor(${passing});\n`, steps)).length, 1, passing);
  }
  for (const text of ["page.clock.runFor(EVERY_MS + 100)", "page.clock.runFor(5000)", "minutesPass(page, 3)"]) {
    assert.deepEqual(await saidOf(`await ${text};\n`, steps), [], text);
  }
});

test("a step may not install a clock on a page whose timers already run", async () => {
  const paused = `When("I pause the logs", async ({ page }) => {
  await page.getByRole("button", { name: "Pause" }).click();
  await expect(page.getByText("Paused: new lines wait until you resume")).toBeVisible();
  // From here the page's timers run only when the scenario says so.
  await page.clock.install();
});
`;
  for (const step of [paused, paused.replace("When(", "Then(")]) {
    const [message, ...more] = await saidOf(step, "dashboard/tests/steps/logs.ts");
    assert.match(message ?? "", /before the page is opened.*"the page's timers run as the scenario says"/i, step);
    assert.deepEqual(more, [], step);
  }
});

test("a clock installed before the page is opened is left alone", async () => {
  for (const [text, file] of [
    [
      `Given("the page's timers run as the scenario says", async ({ page }) => {
  await page.clock.install();
});
`,
      "dashboard/tests/steps/metrics.ts",
    ],
    [
      `async function openEach(page: Page, href: string) {
  await page.clock.install();
  await page.goto(href);
}
When("I open every page", async ({ page }) => openEach(page, "/"));
`,
      "dashboard/tests/steps/page-reads.ts",
    ],
    [
      `When("I resume the logs", async ({ page }) => {
  await page.clock.runFor(EVERY_MS + 100);
});
`,
      "dashboard/tests/steps/logs.ts",
    ],
  ]) {
    assert.deepEqual(await saidOf(text, file), [], text);
  }
});

test("a step may not reload a page and then look what is in view", async () => {
  const tab = `Then("opened on a phone, the open tab {string} is in view", async ({ page }, label: string) => {
  await page.setViewportSize(PHONE);
  await page.reload();
  const tab = page.getByRole("link", { name: label, exact: true });
  await expect(tab).toHaveAttribute("aria-current", "page");
  await expect(tab).toBeInViewport({ ratio: 1 });
});
`;
  const steps = "dashboard/tests/steps/common.ts";
  const [message, ...more] = await saidOf(tab, steps);
  assert.match(message ?? "", /old scroll position.*page\.goto\(page\.url\(\)\)/i);
  assert.deepEqual(more, []);
  const anew = tab.replace("page.reload()", "page.goto(page.url())");
  const unseen = tab.replace("toBeInViewport({ ratio: 1 })", "toBeVisible()");
  // One step reloads, the next one looks: each is its own.
  const apart = `${unseen}Then("the button {string} is in view", async ({ page }, name: string) => {
  await expect(page.getByRole("button", { name, exact: true })).toBeInViewport({ ratio: 1 });
});
`;
  for (const text of [anew, unseen, apart]) assert.deepEqual(await saidOf(text, steps), [], text);
});

test("a step may not take a page it just opened for drawn because nothing on it is busy", async () => {
  const steps = "dashboard/tests/steps/guardrails.ts";
  const opens = `When("I open every tab", async ({ page }) => {
  for (const { href } of surfaces) {
    await page.goto(href);
    await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
    await noteButtons(href);
  }
});
`;
  for (const step of [
    opens,
    opens.replace("goto(href)", "reload()"),
    opens.replace("await expect", "return expect"),
    opens.replace("'[aria-busy=\"true\"]'", "`main [aria-busy='true']`"),
  ]) {
    const [message, ...more] = await saidOf(step, steps);
    assert.match(message ?? "", /React has not started.*`drawn\(page\)`/, step);
    assert.deepEqual(more, [], step);
  }
  const waits = opens.replace("await expect(page.locator('[aria-busy=\"true\"]')).toHaveCount(0)", "await drawn(page)");
  const first = opens.replace("(href);\n", '(href);\n    await expect(page.getByRole("heading")).toBeVisible();\n');
  // One step opens, the next one waits: what came between them is not known here.
  const apart = `When("I open it", async ({ page }) => {
  await page.goto("/");
});
Then("it is read", async ({ page }) => {
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});
`;
  for (const text of [waits, first, apart]) assert.deepEqual(await saidOf(text, steps), [], text);
  // These wait until something is busy, which an empty page never is.
  for (const busy of ["toHaveCount(1)", "not.toHaveCount(0)"]) {
    const some = opens.replace("toHaveCount(0)", busy);
    for (const text of [some, some.replace("goto(href)", "reload()")]) {
      assert.deepEqual(await saidOf(text, steps), [], text);
    }
  }
});

test("a form names the read it is filled from", async () => {
  for (const [filled, file] of [
    [
      `export const Box = ({ draft }: { draft?: Draft }) => (
  <CheckboxField name="environments" defaultChecked={draft ? draft.environments.includes("production") : true} />
);
`,
      "dashboard/src/set-variable.tsx",
    ],
    [
      `export function AccountSize({ cloud }: { cloud: Cloud }) {
  const [choice, setChoice] = useState(accountSize(cloud));
  const save = () => call("clouds.size", { provider: cloud.provider, size: choice });
  return <SizePicker value={choice} onChange={setChoice} onSave={save} />;
}
`,
      "dashboard/src/account-size.tsx",
    ],
    [
      `export function Mode({ project }: { project: Project }) {
  const [mode, setMode] = useState<DockerfileMode>(() => dockerfileModeOf(project.build));
  const save = () => call("projects.update", { name: project.name, dockerfile_path: mode });
  return <Picker value={mode} onChange={setMode} onSave={save} />;
}
`,
      "dashboard/src/build-settings.tsx",
    ],
    [
      `export function Scaling({ cloud }: { cloud: Cloud }) {
  const [mode, setMode] = useState(cloud.scaling);
  const save = () => call("clouds.scaling", { provider: cloud.provider, mode });
  return <Picker value={mode} onChange={setMode} onSave={save} />;
}
`,
      "dashboard/src/clouds.tsx",
    ],
  ]) {
    const [message, ...more] = await saidOf(filled, file);
    assert.match(message ?? "", /writes back.*Name the read it starts from.*startsFrom/i, filled);
    assert.deepEqual(more, [], filled);
    const named = `import { startsFrom } from "./current.tsx";\n${filled}`;
    assert.deepEqual(await saidOf(named, file), [], named);
    // Another thing taken from there names no read.
    const other = `import { useAnswered } from "./current.tsx";\n${filled}`;
    assert.equal((await saidOf(other, file)).length, 1, other);
  }
});

test("a form filled with what the page itself knows is left alone", async () => {
  for (const known of [
    '<RadioField name="provider" defaultValue="hetzner" />',
    '<TextField name="max_servers" defaultValue={MOST} />',
    '<CheckboxField name="environments" defaultChecked />',
    '<CheckboxField name="environments" defaultChecked={true} />',
  ]) {
    assert.deepEqual(await said(known), [], known);
  }
  for (const state of ["false", '""', "() => Date.now()", "openAtFirst", 'known?.way === "password"']) {
    const text = `export function Part() {\n  const [now] = useState(${state});\n  const save = () => call("team.update", { now });\n  return <Button onClick={save}>{now}</Button>;\n}\n`;
    assert.deepEqual(await saidOf(text, "dashboard/src/part.tsx"), [], text);
  }
  // It writes nothing back: who is signed in, as last seen, until the control plane says.
  const session = `export function useSession(): Session {
  const [session, setSession] = useState<Session>(() => {
    const me = keptAnswer("auth.whoami", {});
    return me ? { state: "member", me } : { state: "loading" };
  });
  return session;
}
`;
  assert.deepEqual(await saidOf(session, "dashboard/src/session.tsx"), [], session);
});

test("what is said of each of several things may not run together in one paragraph", async () => {
  for (const words of [
    // A drain, a server removed and edge mode turned off, before pull request 2335.
    'return [began, ...staying(id, done.services ?? []), ...changes].join(" ");',
    'return [said, ...changes].join(" ");',
    // A project deleted, two servers whose builds failed for different reasons, and a variable set.
    'const left = domains.map((domain) => ` ${domain} pointed at it: remove its DNS record.`).join("");',
    'return groups.map((group) => one(group)).map((said, at) => (at ? said : `${said}.`)).join(" ");',
    'return [set, then, ...kept].filter((part) => part !== undefined).join(" ");',
    "return [...said].join(' ');",
    // Other ways to write the same.
    "return [said, ...changes].join(` `);",
    'return domains.flatMap(records).filter(Boolean).join(". ");',
    'return [said].concat(changes).join(" ");',
    'return Array.from(domains, record).join(" ");',
    'return changes.join(" ");',
    'return domains\n  .map(record)\n  // Each its own.\n  .join(" ");',
    'return domains?.map(record).join(" ");',
    'return `${said} ${domains.map(record).join(" ")}`;',
  ]) {
    const text = `export function words() {\n${words}\n}\n`;
    for (const file of ["dashboard/src/server-words.ts", "dashboard/src/servers-page.tsx"]) {
      const [message, ...more] = await saidOf(text, file);
      assert.match(message ?? "", /one paragraph.*a line of its own.*`\.join\("\\n"\)`.*Notice/, `${file}: ${words}`);
      assert.deepEqual(more, [], words);
    }
  }
});

test("a line for each, and a list that is one sentence, a command or a class, are left alone", async () => {
  for (const words of [
    'return [said, ...changes].join("\\n");',
    'return domains.map((domain) => domain.name).join(", ");',
    'return items.length < 2 ? items.join("") : `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`;',
    'return [deployment.branch, deployment.commit, deployment.id].filter(Boolean).join(" ");',
    'return [`Set ${names.map(quoted).join(", ")}.`, then].join(" ");',
    'return [`weft tokens create ${name}`, ...(production ? ["--reach production"] : [])].join(" ");',
  ]) {
    assert.deepEqual(await saidOf(`export function words() {\n${words}\n}\n`, "dashboard/src/words.ts"), [], words);
  }
  for (const element of ['<li key={projects.join(" ")}>{wide}</li>', '<p className={classes.join(" ")}>{wide}</p>']) {
    assert.deepEqual(await said(element), [], element);
  }
});
