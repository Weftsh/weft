// The dashboard as people use it: every page and tab at a desktop's and a phone's width, as the owner and as someone
// they added, and the forms. On a team of its own with a server of its own, so nothing else walked shows in it.
// Core: every page of it, which reads through most of the API
// Covers: web/{dashboard,ui,sdk} bins/control-plane/src/http/{dashboard,page_policy,pages,project_list,related}
// Covers: bins/control-plane/src/{project_list_reads,project_deployments_reads,server_list_reads}
import { address, also, api, area, built, check, CP, deploy, done, equal, includes, lacks, quietly, repo, step, until, write } from "../lib.mjs";
import { close, github, lookAtEach, person, settled, shot, sideways, signIn, statusLines, words } from "../browser.mjs";
import { asked, removing, reveal } from "../forms.mjs";
import { furnish, pages } from "../furnished.mjs";

area("dashboard", "The dashboard, page by page and form by form", { told: true });
let [own, e, gallery, easel] = [];
let visitor;
await step("a team with a project in production, a preview, a failed build, a domain, variables, jobs and tokens", async () => {
  ({ own, machine: e, host: gallery, visitor } = await furnish({ login: "da-own", member: "da-mem", project: "gallery", network: "hall", name: "e", at: "127.0.0.5" }));
}, { timeout: 200_000 });

const PAGES = [...pages("gallery"), ["not-there", "/project/?name=nothing-here"]];
/** What a person can read and press on a page: its headings, its buttons and links by name, its fields. */
const inventory = (page) =>
  page.evaluate(() => {
    const seen = (el) => el.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true }) ?? true;
    const name = (el) => (el.getAttribute("aria-label") ?? el.innerText ?? el.value ?? "").trim().replace(/\s+/g, " ");
    const all = (selector) => [...new Set([...document.querySelectorAll(selector)].filter(seen).map(name).filter(Boolean))];
    return {
      headings: all("h1,h2,h3"),
      buttons: all("button,summary,[role=button]"),
      links: all("a[href]"),
      fields: [...new Set([...document.querySelectorAll("input,select,textarea")].filter(seen).map((el) => el.getAttribute("aria-label") ?? el.labels?.[0]?.innerText ?? el.placeholder ?? el.name).filter(Boolean))],
    };
  });
/** Every page in one person's browser at one width; answers what was wrong. */
async function look(login, width, height, lines) {
  const page = await person({ width, height });
  await quietly(() => signIn(page, login));
  return lookAtEach(page, PAGES.map(([name, at]) => [name, `${CP}${at}`]), {
    counts: (met, name) => !(name === "not-there" && /404/.test(met)),
    look: async (page, name, say) => {
      if (name !== "not-there") await page.locator("h1").first().waitFor({ timeout: 10_000 }).catch(() => say("no heading"));
      await shot(page, `dash-${login}-${width}-${name}`);
      const found = await inventory(page);
      lines.push(`${name}\n  headings: ${found.headings.join(" | ")}\n  buttons: ${found.buttons.join(" | ")}\n  links: ${found.links.join(" | ")}\n  fields: ${found.fields.join(" | ")}`);
    },
  });
}
await step("someone asked onto the team reads who asks and who is on it, says yes, and has the team's first page", async () => {
  const page = await person();
  await signIn(page, "da-mem", { before: async () => {
    // Left unanswered, the dashboard shows nothing of any team, and the way back to who asked.
    await page.goto(`${CP}/`);
    await page.getByRole("link", { name: "See who asked" }).waitFor();
    lacks(await words(page), "gallery", "the page of someone who has not said yes");
    await shot(page, "asked-unanswered");
    await page.getByRole("link", { name: "See who asked" }).click();
  } });
  includes(await words(page), "gallery", "their first page");
  await page.context().close();
}, { guarded: true });
await step("every page and tab, as the owner and as someone they added, at 1280 and 375: no error, no failed request, nothing sideways", async () => {
  const looks = [["da-own", 1280, 900], ["da-own", 375, 800], ["da-mem", 1280, 900], ["da-mem", 375, 800]].map(([login, width, height]) => ({ login, width, height, lines: [] }));
  const faults = await Promise.all(looks.map((l) => look(l.login, l.width, l.height, l.lines)));
  for (const l of looks) write(`${l.login} at ${l.width}:\n${l.lines.join("\n")}`);
  equal(faults.flat(), [], "faults");
}, { timeout: 170_000 });
await step("each line under Worth doing next leads to the place it is done: the project's domains, its settings, the team's members", async () => {
  const page = await person();
  await quietly(() => signIn(page, "da-own"));
  for (const [line, at] of [["Add a custom domain", "/project/?name=gallery&tab=domains"], ["Freeze production when idle", "/project/?name=gallery&tab=settings"], ["Invite a teammate", "/team/?tab=members"]]) {
    await page.goto(`${CP}/`);
    await page.locator("section", { hasText: "Worth doing next" }).getByRole("link", { name: line, exact: true }).click();
    await page.waitForURL(`${CP}${at}`);
    await settled(page);
    equal(await page.locator("main h1").count(), 1, `headings of the page "${line}" leads to`);
  }
  equal(page.met, [], "what went wrong in the browser");
  await page.context().close();
});
await step("the lines under Worth doing next pass over a project that runs only a worker, though it is listed first", async () => {
  await repo("crew", { "worker.js": "setInterval(() => {}, 60_000);\n", Procfile: "worker: node worker.js\n" });
  await own.weft("projects create crew --repo acme/crew", { code: 0 });
  equal((await deploy("crew", [], { token: own.token, as: "da-own" })).running?.no_site, true, "what the API says: no_site");
  const page = await person();
  await quietly(() => signIn(page, "da-own"));
  await page.goto(`${CP}/`);
  const next = page.locator("section", { hasText: "Worth doing next" });
  await page.getByRole("link", { name: "crew", exact: true }).waitFor();
  for (const [line, tab] of [["Add a custom domain", "domains"], ["Freeze production when idle", "settings"]]) {
    equal(await next.getByRole("link", { name: line, exact: true }).getAttribute("href"), `/project/?name=gallery&tab=${tab}`, line);
  }
  await page.context().close();
  await own.weft("projects delete crew", { code: 0 });
}, { timeout: 170_000 });
await step("the freeze line under Worth doing next passes over a static site listed first, which the custom domain line leads to", async () => {
  await repo("flyer", { "index.html": "<h1>flyer</h1>\n" });
  await own.weft("projects create flyer --repo acme/flyer", { code: 0 });
  equal((await deploy("flyer", [], { token: own.token, as: "da-own" })).running?.site?.kind, "files", "what the API says it runs");
  const page = await person();
  await quietly(() => signIn(page, "da-own"));
  await page.goto(`${CP}/`);
  const next = page.locator("section", { hasText: "Worth doing next" });
  await page.getByRole("link", { name: "flyer", exact: true }).waitFor();
  for (const [line, at] of [["Add a custom domain", "flyer&tab=domains"], ["Freeze production when idle", "gallery&tab=settings"]]) {
    equal(await next.getByRole("link", { name: line, exact: true }).getAttribute("href"), `/project/?name=${at}`, line);
  }
  await page.context().close();
  await own.weft("projects delete flyer", { code: 0 });
}, { timeout: 170_000 });
await step("a page left for hours and opened again while its answer is slow says how old it is, until that is in", async () => {
  const back = await person({ width: 375, height: 800 });
  await back.clock.install();
  await quietly(() => signIn(back, "da-own"));
  await back.goto(`${CP}/servers/`);
  await settled(back);
  await back.getByRole("link", { name: "Projects", exact: true }).click();
  await settled(back);
  await back.clock.fastForward(3 * 3_600_000);
  const held = Promise.withResolvers();
  await back.route("**/v1/servers", async (route) => {
    await held.promise;
    await route.continue();
  });
  await back.getByRole("link", { name: "Servers", exact: true }).click();
  const line = back.locator("main > div[aria-hidden]", { hasText: "Showing this page as it was 3 hours ago. Catching up…" });
  await line.waitFor();
  await shot(back, "servers-as-they-were");
  equal(await sideways(back), 0, "pixels past the phone's edge");
  held.resolve();
  await line.waitFor({ state: "detached" });
  await back.context().close();
});

let page;
const go = async (at) => {
  await page.goto(`${CP}${at}`);
  await settled(page);
};
const mine = (at) => quietly(async () => (await api("GET", at, { token: own.token, who: "da-own" })).json());
await step("a variable is set, seen in the list without its value, and removed once its name is typed", async () => {
  page = await person();
  await signIn(page, "da-own");
  await go("/project/?name=gallery&tab=variables");
  await reveal(page, "Set a variable");
  await page.getByLabel("Name").fill("PAINT");
  await page.getByLabel("Value").fill("ultramarine-9");
  await page.getByRole("checkbox", { name: "Previews" }).click();
  await page.getByRole("button", { name: "Save variable" }).click();
  await page.getByRole("list", { name: "Variables" }).getByRole("listitem").filter({ hasText: "PAINT" }).waitFor();
  await shot(page, "form-variable-set");
  lacks(await words(page), "ultramarine-9", "the page");
  const kept = (await mine("/v1/projects/gallery/env")).variables.find((v) => v.name === "PAINT");
  equal(kept.environments, ["production"], "the environments PAINT is in");
  await removing(page, "Remove", "PAINT");
  await until("PAINT to be gone", async () => !(await mine("/v1/projects/gallery/env")).variables.some((v) => v.name === "PAINT"));
}, { guarded: true });
await step("an edit that unticks production asks first, and takes the value away there only once its name is typed", async () => {
  const kept = async () => (await mine("/v1/projects/gallery/env")).variables.find((v) => v.name === "FRAME")?.environments.toSorted();
  await go("/project/?name=gallery&tab=variables");
  await reveal(page, "Set a variable");
  await page.getByLabel("Name").fill("FRAME");
  await page.getByLabel("Value").fill("walnut-7");
  await page.getByRole("button", { name: "Save variable" }).click();
  await page.getByRole("button", { name: "Edit FRAME" }).click();
  const form = page.getByRole("form", { name: "Edit FRAME" });
  await form.getByRole("checkbox", { name: "Production" }).click();
  const save = form.getByRole("button", { name: "Save changes" });
  await save.click();
  const dialog = page.getByRole("alertdialog");
  await dialog.waitFor();
  await shot(page, "form-variable-untick");
  includes(await dialog.innerText(), "removes the value FRAME has in production of gallery", "the dialog");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await dialog.waitFor({ state: "detached" });
  equal(await kept(), ["preview", "production"], "the environments FRAME is in after Cancel");
  await save.click();
  await dialog.getByLabel("Type FRAME to confirm").fill("FRAME");
  await dialog.getByRole("button", { name: "Remove FRAME from production" }).click();
  await page.getByRole("list", { name: "Variables" }).getByRole("listitem").filter({ hasText: "FRAME" }).getByText("Previews only").waitFor();
  equal(await kept(), ["preview"], "the environments FRAME is in once confirmed");
  await removing(page, "Remove", "FRAME");
}, { guarded: true });
await step("a tab whose list was refused says why, and Try again reads it there and then", async () => {
  const env = "**/v1/projects/gallery/env";
  await page.route(env, (route) => route.fulfill({ status: 500, json: { code: "internal", message: "the database did not answer" } }));
  await go("/project/?name=gallery&tab=variables");
  const again = page.getByRole("button", { name: "Try again to read the variables" });
  await again.waitFor();
  includes(await words(page), "the database did not answer", "the tab whose list was refused");
  await shot(page, "variables-refused");
  equal(await sideways(page), 0, "pixels past the page's edge");
  await page.unroute(env);
  // The refusals made up above are no errors of the app's: the last step looks for those. One after the press is.
  page.met = page.met.filter((m) => !(/\b500\b/.test(m) && m.includes("/v1/projects/gallery/env")));
  await again.click();
  await page.getByRole("list", { name: "Variables" }).waitFor();
  lacks(await words(page), "the database did not answer", "the tab once it was read again");
});
await step("a button, a field and a box to tick look like what they are: apart from the page around them", async () => {
  await go("/project/?name=gallery&tab=variables");
  await reveal(page, "Set a variable");
  const looks = await page.evaluate(() => {
    const seen = (style, side) => ({ filled: !/^(transparent|rgba\(.*, 0\))$/.test(style.backgroundColor), edged: parseFloat(style.borderTopWidth) > 0 && style.borderTopStyle !== "none", ...side });
    const named = (selector, name) => [...document.querySelectorAll(selector)].find((el) => (el.getAttribute("aria-label") ?? el.labels?.[0]?.innerText ?? el.innerText ?? "").trim() === name);
    const box = [...document.querySelectorAll("[role=checkbox]")].find((el) => el.closest("label")?.innerText.includes("Previews"));
    return {
      "Save variable": seen(getComputedStyle(named("button", "Save variable"))),
      Name: seen(getComputedStyle(named("input", "Name"))),
      Previews: box && seen(getComputedStyle(box), { shown: box.getBoundingClientRect().width >= 12 && Number(getComputedStyle(box).opacity) > 0 }),
    };
  });
  write(JSON.stringify(looks, null, 1));
  check(looks["Save variable"].filled, "Save variable has no colour of its own: it reads as a word on the page");
  check(looks.Previews?.shown && (looks.Previews.filled || looks.Previews.edged), "the box to tick beside Previews cannot be seen");
});
await step("a domain is added with its record shown, and removed", async () => {
  await go("/project/?name=gallery&tab=domains");
  await reveal(page, "Add a domain");
  await page.getByRole("textbox", { name: "Domain", exact: true }).fill("form.walk.example.edu");
  await page.getByRole("button", { name: "Add domain", exact: true }).click();
  await page.getByRole("list", { name: "Domains" }).getByRole("link", { name: "form.walk.example.edu" }).waitFor();
  includes(await words(page), gallery, "the record to make");
  await shot(page, "form-domain-added");
  await removing(page, "Remove", "form.walk.example.edu");
  await until("the domain to be gone", async () => !JSON.stringify(await mine("/v1/projects/gallery/domains")).includes("form.walk"));
});
// Before the step that rolls back: after that a deploy no longer goes to production by itself.
await step("a project's memory is changed on its Settings tab, which says so before and after the deploy that gives it, and 64 is refused", async () => {
  const line = page.getByRole("listitem", { name: "Memory", exact: true });
  const says = (what) => line.getByText(what, { exact: true }).waitFor({ timeout: 10_000 });
  const save = async (production) => {
    await reveal(page, "Change the memory");
    await line.getByRole("textbox", { name: "Production" }).fill(production);
    await line.getByRole("button", { name: "Save the memory" }).click();
  };
  await go("/project/?name=gallery&tab=settings");
  await says("Production 512 MB, previews 256 MB");
  await save("64");
  includes(await line.getByRole("alert").innerText(), "64 is not an amount of memory Weft gives an app", "what 64 is told");
  await save("128");
  equal(await line.getByRole("status").innerText(), "Saved: production gets 128 MB from its next deploy. What runs now is not restarted.", "what the change is told");
  await says("Production 128 MB from its next deploy (512 MB now), previews 256 MB");
  for (const width of [375, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    equal(await sideways(page), 0, `pixels past the edge at ${width}`);
    await shot(page, `form-memory-${width}`);
  }
  await deploy("gallery", [], { token: own.token, as: "da-own" });
  await until("the deploy's memory to be what is set aside", async () => (await mine("/v1/projects/gallery")).memory.production.now_mb === 128);
  await go("/project/?name=gallery&tab=settings");
  await says("Production 128 MB, previews 256 MB");
}, { timeout: 170_000 });
await step("a branch is deployed from the page, its build followed live, then promoted and rolled back", async () => {
  await go("/project/?name=gallery");
  await reveal(page, "Deploy a branch");
  await page.getByLabel("Branch").fill("second");
  await page.getByRole("button", { name: "Deploy", exact: true }).click();
  const newest = await until("the deploy to be made", async () => { const [d] = await mine("/v1/projects/gallery/deployments"); return d?.branch === "second" && d; });
  await built("gallery", { id: newest.id, token: own.token });
  // Ready, then, once its server has said so, what its app does (decision 0097).
  const newestRow = page.getByRole("list", { name: "Deployments" }).getByRole("listitem").first();
  await until("the page to say it is ready", async () => /Ready|Running|Idle/.test(await newestRow.innerText()), { timeout: 30_000 }).catch(async (late) => { await shot(page, "form-branch-late"); throw new Error(`${late.message}; it says: ${await newestRow.innerText()}`); });
  await shot(page, "form-branch-deployed");
  await page.getByRole("list", { name: "Deployments" }).getByRole("listitem").first().getByRole("button", { name: /^Promote/ }).click();
  await until("the branch to be in production", async () => (await visitor(gallery)).text.includes("gallery v1"), { timeout: 40_000 });
  await settled(page);
  await page.getByRole("button", { name: "Roll back" }).first().click();
  await until("production to be back", async () => (await visitor(gallery)).text.includes("gallery v2"), { timeout: 40_000 });
  await settled(page);
  await shot(page, "form-rolled-back");
}, { timeout: 200_000 });
await step("a member is added and removed, and an agent's token, made with the command the page writes, comes into its list and is revoked", async () => {
  await go("/team/?tab=members");
  await reveal(page, "Add a member");
  const form = page.getByRole("form", { name: "Add a member" });
  await form.getByRole("textbox", { name: "GitHub login" }).fill("da-guest");
  await form.getByRole("button", { name: "Add" }).click();
  // GitHub confirms who adds them, and nobody is added until it has (decision 0042).
  await page.getByLabel("GitHub login").waitFor();
  check(!JSON.stringify(await mine("/v1/members")).includes("da-guest"), "da-guest is added before GitHub confirms who asked");
  await github(page, "da-own");
  await page.getByRole("link", { name: "Back to your team" }).waitFor();
  write(await words(page));
  await go("/team/?tab=members");
  await page.getByRole("list", { name: "Members" }).getByRole("listitem").filter({ hasText: "da-guest" }).waitFor();
  await shot(page, "form-member-added");
  await removing(page, "Remove", "da-guest");
  await until("da-guest to be gone", async () => !JSON.stringify(await mine("/v1/members")).includes("da-guest"));
  await go("/team/?tab=tokens");
  await reveal(page, "New token");
  const tokens = page.getByRole("form", { name: "Make a token for an agent" });
  await tokens.getByRole("textbox", { name: "Name" }).fill("da-form");
  await tokens.getByRole("combobox", { name: "Project" }).selectOption("gallery");
  await tokens.getByText(/^weft tokens create /).waitFor();
  const command = (await tokens.getByText(/^weft tokens create /).innerText()).trim();
  equal(command, "weft tokens create --name da-form --project gallery", "the command that makes it");
  const made = /\bwbt_[0-9a-f]+/.exec((await own.weft(command.replace(/^weft /, ""), { code: 0 })).out)[0];
  equal((await api("GET", "/v1/projects/gallery", { token: made, who: "da-form" })).status, 200, "the token the terminal showed");
  // The list, open all along, comes to have it by itself.
  await page.getByRole("list", { name: "Tokens" }).getByRole("listitem").filter({ hasText: "da-form" }).waitFor();
  lacks(await words(page), made, "the page");
  const { id } = [(await mine("/v1/tokens")).tokens ?? (await mine("/v1/tokens"))].flat().find((t) => t.name === "da-form");
  also(new RegExp(id, "g"), "tok_<id>");
  await removing(page, "Revoke", id);
  equal((await api("GET", "/v1/projects/gallery", { token: made, who: "da-form" })).status, 401, "the token once revoked");
}, { guarded: true });
await step("a project is made from the form, deployed at once, and deleted once its name is typed", async () => {
  await repo("easel", { "index.html": "<h1>easel</h1>" });
  await go("/");
  await reveal(page, "New project");
  await page.getByLabel("Name").fill("easel");
  await page.getByLabel("GitHub repository").fill("acme/easel");
  await shot(page, "form-new-project");
  await page.getByRole("button", { name: "Deploy", exact: true }).click();
  await page.waitForURL(/\/project\/\?name=easel/);
  await built("easel", { token: own.token });
  easel = await address("easel", { token: own.token });
  await until("easel to answer", async () => (await e.visit(easel)).text.includes("easel"), { timeout: 40_000 });
  await settled(page);
  await shot(page, "form-first-deploy");
  await own.weft("domains add easel easel.walk.example", { code: 0 });
  await go("/project/?name=easel&tab=settings");
  for (const width of [375, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    await asked(page, "Delete", "easel");
    await shot(page, `form-delete-project-${width}`, { fullPage: false });
    if (width === 375) await page.keyboard.press("Escape");
  }
  await page.keyboard.press("Escape");
  await removing(page, "Delete", "easel");
  await until("easel to be gone", async () => !(await mine("/v1/projects")).some((p) => p.name === "easel"));
  await until("the router to stop serving it", async () => (await e.visit(easel)).status === 404, { timeout: 40_000 });
  await settled(page);
  const word = await page.getByText("Deleted easel.").first().innerText();
  write(word);
  equal(word.split("\n").at(-1), "easel.walk.example pointed at it: remove its DNS record.", "the last line it says, on its domain");
  for (const width of [375, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    await shot(page, `form-project-deleted-${width}`);
  }
  await page.reload();
  await settled(page);
  equal(await page.getByText("Deleted easel.").count(), 0, "times it is said once more");
}, { timeout: 170_000 });
await step("a wrong name is refused in the form, in words, with nothing made", async () => {
  await go("/");
  await reveal(page, "New project");
  await page.getByLabel("Name").fill("Not A Name!");
  await page.getByLabel("GitHub repository").fill("acme/easel");
  await page.getByRole("button", { name: "Deploy", exact: true }).click();
  const alert = page.getByRole("form", { name: "New project" }).getByRole("alert").first();
  await alert.waitFor().catch(() => {});
  write(`(browser) the form says: ${(await alert.count()) ? (await alert.innerText()).trim() : "nothing"}`);
  equal((await mine("/v1/projects")).map((p) => p.name), ["gallery"], "the team's projects");
});
await step("an app that went over its memory says so above its project's deployments, which leads to the setting that gives it more", async () => {
  // Asked for more, it takes 16 MB forty times a second until it is stopped.
  await repo("glutton", { "server.js": `const kept = []; require("node:http").createServer((q, r) => {
  if (q.url === "/more") setInterval(() => kept.push(Buffer.alloc(16 << 20, 1)), 25);
  r.end("fed " + q.url);
}).listen(process.env.PORT);`, "package.json": { name: "glutton", scripts: { start: "node server.js" } } });
  for (const make of ["create glutton --repo acme/glutton", "update glutton --memory-production 128"]) await own.weft(`projects ${make}`, { code: 0 });
  await deploy("glutton", [], { token: own.token, as: "da-own" });
  const glutton = await address("glutton", { token: own.token });
  await until("glutton to answer", async () => (await e.visit(glutton, "/more")).text === "fed /more", { timeout: 40_000 });
  await until("its server to say it went over", async () => (await mine("/v1/projects/glutton/deployments"))[0].app?.over_memory, { timeout: 60_000 });
  await go("/project/?name=glutton");
  const line = statusLines(page).filter({ hasText: "went over its 128 MB of memory" });
  includes(await line.innerText(), "and was started again. Give it more in Settings, then deploy.", "the line above the list");
  for (const width of [375, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    equal(await sideways(page), 0, `pixels past the edge at ${width}`);
    await shot(page, `over-memory-${width}`);
  }
  await line.getByRole("link", { name: "Settings" }).click();
  await page.getByRole("listitem", { name: "Memory", exact: true }).waitFor();
}, { timeout: 170_000 });
await step("someone removed from the team has no page of it from their next look", async () => {
  const theirs = await person();
  await signIn(theirs, "da-mem");
  includes(await words(theirs), "gallery", "their first page");
  await own.weft("members remove da-mem", { code: 0 });
  await theirs.goto(`${CP}/project/?name=gallery`);
  await settled(theirs);
  lacks(await words(theirs), "Hang two more pictures", "the project's page");
  await shot(theirs, "removed-member");
  await theirs.context().close();
}, { guarded: true });
await step("signing out ends it: the page asks to sign in, and Back shows nothing of the team", async () => {
  equal(page.met.filter((m) => !/40[04]|422/.test(m) && !/401 (GET .*\/v1\/(me|projects)|\(Unauthorized\) \(.*\/v1\/(me|projects)\))$/.test(m)), [], "errors in the owner's browser through all of this");
  await go("/project/?name=gallery");
  await page.getByRole("button", { name: "Sign out" }).first().click();
  await page.getByRole("link", { name: /Continue with GitHub/ }).first().waitFor();
  await page.goBack().catch(() => {});
  await settled(page);
  lacks(await words(page), "Hang two more pictures", "the page Back leads to");
  await page.context().close();
}, { guarded: true });
await close();
await e?.die();

done();
