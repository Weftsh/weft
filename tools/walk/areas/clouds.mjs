// Servers Weft makes in a cloud account, through the stand-in for the providers' APIs; and edge mode, as far as here.
// Covers: crates/*/src/{clouds,cloud,cloud_sizes,cloud_tokens,cloud_errors,compute,edge}
// Covers: crates/application/src/autoscaling crates/domain/src/autoscale
// Covers: crates/contracts/src/{catalog_clouds,catalog_edge} bins/control-plane/src/http/{clouds,cloud_sizes}
// Covers: bins/control-plane/src/{cloud,autoscaler} bins/cli/src/clouds
// Covers: web/dashboard/src/{clouds,cloud-words,connect-cloud,size-picker,size-words} web/sdk/src/clouds.ts
// Covers: crates/adapters/cloud crates/adapters/postgres/src/clouds tools/e2e/cloud.mjs
import { area, ask, check, CP, done, equal, includes, lacks, notHere, quietly, step, until, weft, write } from "../lib.mjs";
import { close, person, settled, shot, sideways, signIn, words } from "../browser.mjs";
import { reveal } from "../forms.mjs";
import { newcomer } from "../team.mjs";

area("clouds", "Servers made in the team's own cloud account", { told: true });
const TOKEN = { HCLOUD_TOKEN: "walk-hetzner-token" };
let uma;
await step("a cloud account is connected only with a token the provider takes, in a region it has", async () => {
  uma = await newcomer("cl-uma");
  await uma.weft("clouds list", { code: 0 });
  includes((await uma.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: { HCLOUD_TOKEN: "bad-token" }, code: 3 })).all, "unable to authenticate");
  includes((await uma.weft("clouds connect hetzner --region fra1 --max-servers 2", { env: TOKEN, code: 3 })).all, "fsn1");
  await uma.weft("clouds connect nowhere --region fsn1 --max-servers 2", { env: TOKEN });
  await uma.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: TOKEN, code: 0 });
  lacks((await uma.weft("--json clouds list", { code: 0 })).out, "walk-hetzner-token");
}, { guarded: true });
await step("a team with no server gets its first from the autoscaler, at its next look, and the log says why", async () => {
  const got = await until("the autoscaler to add one", async () => { const list = (await uma.weft("--json servers list", { code: 0 })).json(); return (list.servers ?? list).length === 1; }, { timeout: 60_000 });
  equal(got, true, "one server");
  await uma.weft("servers list", { code: 0 });
  includes((await uma.weft("activity", { code: 0 })).out, /autoscaler: added srv_\w+ in hetzner/);
});
await step("its scaling, limit and size are set within what the provider offers", async () => {
  await uma.weft("clouds scaling hetzner dry-run", { code: 0 });
  await uma.weft("clouds scaling hetzner sometimes", { code: 3 });
  await uma.weft("clouds sizes hetzner", { code: 0 });
  await uma.weft("clouds size hetzner cx32", { code: 0 });
  await uma.weft("clouds size hetzner enormous", { code: 3 });
  await uma.weft("clouds limit hetzner 3", { code: 0 });
  await uma.weft("clouds limit hetzner 2", { code: 0 });
  await uma.weft("clouds scaling hetzner off", { code: 0 });
  await uma.weft("clouds list", { code: 0 });
});
await step("servers are made up to the limit and no further, and what each is shows while it starts", async () => {
  await uma.weft("servers create hetzner", { code: 0 });
  await uma.weft("servers create hetzner", { code: 6 });
  await uma.weft("servers list", { code: 0 });
  await uma.weft("clouds disconnect hetzner", { code: 6 });
  await uma.weft("clouds limit hetzner 1");
});
await step("another team sees none of it", async () => {
  lacks((await weft("clouds list", { code: 0 })).out, "hetzner fsn1");
}, { guarded: true });
await step("edge mode asks for a server that could hold the address, and says so when there is none", async () => {
  await uma.weft("edge", { code: 0 });
  const refused = await uma.weft("edge enable hetzner");
  check(refused.code !== 0, "edge mode went on with servers that never started");
  await uma.weft("edge disable");
});
await step("edge mode on, its address held and handed over", async () => notHere("holding an address takes `ip route` changes on this machine, and the stand-in's servers never boot"));
await step("destroyed servers go, once, and the account can then be disconnected", async () => {
  const list = (await uma.weft("--json servers list", { code: 0 })).json();
  const made = (list.servers ?? list).filter((s) => s.id !== "srv_a");
  equal(made.length, 2, "servers made");
  for (const s of made) await uma.weft(["servers", "destroy", s.id], { code: 0 });
  await uma.weft(["servers", "destroy", made[0].id], { code: 5 });
  await uma.weft("clouds disconnect hetzner", { code: 0 });
  await uma.weft("clouds disconnect hetzner", { code: 5 });
  await uma.weft("activity", { code: 0 });
});
const onServers = async (login) => {
  const page = await person();
  await signIn(page, login);
  await page.goto(`${CP}/servers/`);
  await settled(page);
  return page;
};
/** Connects Hetzner in fsn1 with `token` in the form, which it answers. */
const connects = async (page, token) => {
  await reveal(page, "Add a server");
  await page.getByText("Servers Weft makes in your cloud", { exact: true }).click();
  const form = page.getByRole("form", { name: "Connect a cloud account" });
  await form.getByRole("textbox", { name: "Region" }).fill("fsn1");
  await form.getByLabel("API token").first().fill(token);
  await form.getByRole("button", { name: "Connect the account" }).click();
  return form;
};
await step("while a server's machine may still be made, another account's token waits, in the CLI and in the form, and nobody is offered to leave it", async () => {
  const wes = await newcomer("cl-wes");
  await wes.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: { HCLOUD_TOKEN: "walk-hetzner-lost" }, code: 0 });
  await wes.weft("clouds scaling hetzner off", { code: 0 });
  const asked = (at, options = {}) => quietly(() => ask(`http://127.0.0.1:4702${at}`, { headers: { authorization: "Bearer walk-hetzner-lost", "content-type": "application/json" }, ...options }));
  await asked("/stand-in/next", { method: "POST", body: JSON.stringify({ create: "lost" }) });
  check((await wes.weft("servers create hetzner")).code !== 0, "a create whose answer was lost went well");
  // Removed there, so that no token's list has it.
  for (const s of (await asked("/v1/servers")).json().servers) await asked(`/v1/servers/${s.id}`, { method: "DELETE" });
  const other = { HCLOUD_TOKEN: "walk-hetzner-other" };
  const said = (await wes.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: other, code: 6 })).all;
  includes(said, /has not said yet whether it made srv_\w+: try again in \d+ min/);
  lacks(said, "--leave-servers", "the refusal");
  const page = await onServers("cl-wes");
  const form = await connects(page, other.HCLOUD_TOKEN);
  await form.getByRole("alert").first().waitFor();
  await settled(page);
  includes((await form.getByRole("alert").first().innerText()), "try again in");
  equal(await page.getByRole("button", { name: /^Connect all the same/ }).count(), 0, "buttons that offer to leave it");
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 900 });
    await settled(page);
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `clouds-waits-${width}`);
  }
  await page.context().close();
}, { guarded: true });
await step("connected again with a token that sees none of the servers Weft made, an account is refused, in the CLI and in the form, until a person says to leave them", async () => {
  const vic = await newcomer("cl-vic");
  await vic.weft("clouds connect hetzner --region fsn1 --max-servers 1", { env: { HCLOUD_TOKEN: "walk-hetzner-first" }, code: 0 });
  await vic.weft("clouds scaling hetzner off", { code: 0 });
  // One may have been added between the two, at the autoscaler's look.
  if ((await vic.weft("servers create hetzner")).code !== 0) includes((await vic.weft("servers list", { code: 0 })).out, "srv_");
  const other = { HCLOUD_TOKEN: "walk-hetzner-second" };
  includes((await vic.weft("clouds connect hetzner --region fsn1 --max-servers 1", { env: other, code: 6 })).all, "--leave-servers");
  const page = await onServers("cl-vic");
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 900 });
    await shot(page, `clouds-servers-${width}`);
  }
  await page.setViewportSize({ width: 1280, height: 900 });
  const form = await connects(page, other.HCLOUD_TOKEN);
  await page.getByRole("button", { name: /^Connect all the same/ }).waitFor();
  write(`the form says: ${(await form.getByRole("alert").first().innerText()).trim()}`);
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 900 });
    await settled(page);
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `clouds-refused-${width}`);
  }
  await page.getByRole("button", { name: /^Connect all the same/ }).click();
  const dialog = page.getByRole("alertdialog");
  await dialog.waitFor();
  write(`it asks once more: ${(await dialog.innerText()).trim().replace(/\s+/g, " ")}`);
  await shot(page, "clouds-leaving-375", { fullPage: false });
  await dialog.getByLabel("Type hetzner to confirm").fill("hetzner");
  await dialog.getByRole("button", { name: "Connect and leave them" }).click();
  await dialog.waitFor({ state: "hidden" });
  await settled(page);
  lacks(await words(page), "walk-hetzner-second", "the page");
  await page.context().close();
  await vic.weft("servers list", { code: 0 });
  await vic.weft("clouds list", { code: 0 });
}, { guarded: true });
await close();
done();
