// Server Hygiene & Patch Status (decision 0212): three servers whose files are made up here, one kept well, one behind
// and one that says too little; what the CLI, an agent and the dashboard say of each, and that none of it stops a deploy.
import fs from "node:fs";
import path from "node:path";
import { address, area, check, deploy, done, E, equal, includes, quietly, repo, step, until, write } from "../lib.mjs";
import { close, person, settled, shot, sideways, signIn, words } from "../browser.mjs";
import { agentWith } from "../over-mcp.mjs";
import { newcomer, server } from "../team.mjs";

area("hygiene", "Server Hygiene & Patch Status: what is said of a server kept well, one behind and one that says too little");
const TIMER = "etc/systemd/system/timers.target.wants/apt-daily-upgrade.timer";
/** An Ubuntu server's files as its packages leave them, each check on it answered and well; `spoiled` puts others there. */
function host(name, spoiled = {}) {
  const at = `${E}/walk/host-${name}`;
  fs.rmSync(at, { recursive: true, force: true });
  const files = {
    "etc/ssh/sshd_config": "Include /etc/ssh/sshd_config.d/*.conf\nUsePAM yes\nKbdInteractiveAuthentication no\n",
    "etc/ssh/sshd_config.d/00-walk.conf": "PasswordAuthentication no\n",
    "etc/apt/apt.conf.d/20auto-upgrades": 'APT::Periodic::Update-Package-Lists "1";\nAPT::Periodic::Unattended-Upgrade "1";\n',
    "etc/ufw/ufw.conf": "ENABLED=yes\nLOGLEVEL=low\n",
    "usr/bin/unattended-upgrade": "",
    "var/lib/update-notifier/updates-available": "\n3 updates can be applied immediately.\n",
    "var/lib/apt/periodic/update-success-stamp": "",
    ...spoiled,
  };
  for (const [file, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(`${at}/${file}`), { recursive: true });
    if (typeof text === "string") fs.writeFileSync(`${at}/${file}`, text);
    else fs.symlinkSync(text.to, `${at}/${file}`);
  }
  fs.mkdirSync(path.dirname(`${at}/${TIMER}`), { recursive: true });
  fs.symlinkSync("/usr/lib/systemd/system/apt-daily-upgrade.timer", `${at}/${TIMER}`);
  return at;
}
const nora = await newcomer("hy-nora");
// Servers are listed by ids made up for the run: written down in the order of their addresses.
const inOrder = (said) => JSON.stringify((said.servers ?? said).sort((a, b) => a.address?.localeCompare(b.address)), null, 1);
const all = async () => { const said = (await nora.weft(["--json", "servers", "list"], { code: 0, short: (out) => inOrder(JSON.parse(out)) })).json(); return said.servers ?? said; };
const hygiene = (one) => until(`${one.name}'s hygiene`, async () => (await all()).find((s) => s.id === one.id)?.hygiene, { timeout: 90_000, every: 1000 });
/** What is said of a server's hygiene, its certificate's days and versions left out. */
const told = (name, said) => write(`${name}: ${said.standing}: ${said.summary}\n  ${JSON.stringify({ security: said.security_updates_pending, updates: said.updates_pending, reboot: said.reboot_required, upgrades: said.unattended_upgrades, passwords: said.ssh_password_auth, firewall: said.firewall_active, unknown: said.unknown })}`);
const BEHIND = {
  "etc/ssh/sshd_config.d/00-walk.conf": "PasswordAuthentication yes\n",
  "etc/apt/apt.conf.d/20auto-upgrades": 'APT::Periodic::Unattended-Upgrade "0";\n',
  "etc/ufw/ufw.conf": "ENABLED=no\n",
  "var/lib/update-notifier/updates-available": "\n14 updates can be applied immediately.\n12 of these updates are standard security updates.\n1 additional security update can be applied with ESM Apps.\n",
  "run/reboot-required": "*** System restart required ***\n",
};
let [kept, behind, shut, hook] = [];

await step("a server behind on its updates, with passwords on, no firewall and a restart waiting is said to need attention, and why", async () => {
  hook = /whook_\w+/.exec((await nora.weft(["webhooks", "create", "--url", "https://hooks.walk.example/hygiene", "--event", "server.hygiene_alert"], { code: 0 })).out)[0];
  behind = await server(nora, { name: "o", address: "127.0.0.15", host: host("o", BEHIND) });
  const said = await hygiene(behind);
  told("the one behind", said);
  equal(said.standing, "attention", "its standing");
  equal([said.security_updates_pending, said.updates_pending, said.reboot_required, said.ssh_password_auth, said.firewall_active, said.unattended_upgrades], [12, 14, true, true, false, "inactive"], "what was read");
  for (const word of ["12 security updates", "reboot required", "firewall"]) includes(said.summary, word);
}, { timeout: 120_000 });
await step("none of it stops a deploy to that server", async () => {
  await repo("hygiene", { "index.html": "<h1>served all the same</h1>\n" });
  await nora.weft("projects create hygiene --repo acme/hygiene", { code: 0 });
  await deploy("hygiene", [], { token: nora.token, as: "hy-nora" });
  const at = await address("hygiene", { token: nora.token, as: "hy-nora" });
  await quietly(() => until("the app on it to answer", async () => (await behind.visit(at)).status === 200, { timeout: 30_000 }));
  equal((await behind.visit(at)).status, 200, "the app on it");
});
await step("one kept well is said to be ok, and one whose files say too little to be unknown, each check not answered named", async () => {
  kept = await server(nora, { name: "p", address: "127.0.0.16", host: host("p") });
  // cloud-init's drop-in, which only root can read, comes first; and apt has not read its lists for a week.
  const dir = host("q", { "etc/ssh/sshd_config.d/00-walk.conf": { to: "00-walk.conf" } });
  const week = Date.now() / 1000 - 7 * 86_400;
  fs.utimesSync(`${dir}/var/lib/apt/periodic/update-success-stamp`, week, week);
  shut = await server(nora, { name: "q", address: "127.0.0.17", host: dir });
  const [well, little] = [await hygiene(kept), await hygiene(shut)];
  told("the one kept well", well);
  equal([well.standing, well.unknown ?? []], ["ok", []], "of the one kept well");
  told("the one that says too little", little);
  equal([little.standing, little.ssh_password_auth ?? null, little.security_updates_pending ?? null], ["unknown", null, null], "of the one that says too little");
  check(little.unknown?.length === 2, `what it does not know: ${JSON.stringify(little.unknown)}`);
}, { timeout: 160_000 });
await step("weft servers list, weft servers diagnose and an agent's list_servers say the same of each", async () => {
  const of = (one) => Number(/127\.0\.0\.(\d+)/.exec(one)?.[1] ?? 0);
  const list = (await nora.weft("servers list", { code: 0, short: (out) => out.split(/\n(?=srv_)/).sort((a, b) => of(a) - of(b)).join("\n") })).out;
  const agent = await agentWith(nora.token);
  const theirs = (await quietly(() => agent.call("list_servers"))).json();
  write(`an agent's list_servers: ${inOrder(theirs)}`);
  for (const one of [behind, kept, shut]) {
    const said = (await all()).find((s) => s.id === one.id).hygiene;
    includes(list, said.summary, "weft servers list");
    const line = (await nora.weft(["servers", "diagnose", one.id], { code: 0, short: (out) => out.split("\n").filter((l) => /Hygiene/.test(l)).join("\n") })).out;
    includes(line, `Server Hygiene & Patch Status is ${said.standing}: ${said.summary}.`, "weft servers diagnose");
    equal((theirs.servers ?? theirs).find((s) => s.id === one.id).hygiene.summary, said.summary, "list_servers");
  }
  agent.stop();
});
await step("the Servers page shows each standing and says whose the server's security is, at 1280 and at 375", async () => {
  const page = await person();
  await signIn(page, "hy-nora");
  await page.goto("http://127.0.0.1:4700/servers/");
  await page.getByRole("region", { name: "Server Hygiene & Patch Status" }).nth(2).waitFor();
  await settled(page);
  const cards = await page.getByRole("region", { name: "Server Hygiene & Patch Status" }).allInnerTexts();
  equal(cards.map((text) => text.split("\n").find((l) => /^(ok|attention|unknown)$/.test(l))).sort(), ["attention", "ok", "unknown"], "the standings shown");
  for (const text of cards) includes(text, "You own your server's security");
  includes(await words(page), "12 security updates", "the page");
  await shot(page, "hygiene-servers-1280");
  await page.setViewportSize({ width: 375, height: 812 });
  await settled(page);
  equal(await sideways(page), 0, "pixels it scrolls sideways at 375");
  await shot(page, "hygiene-servers-375");
  equal(page.met, [], "what went wrong in the browser");
  await page.context().close();
});
await step("updated and restarted, the server that was behind is said to be ok", async () => {
  await behind.stop(["running"]);
  behind.host = host("o");
  behind.agent();
  const said = await until("it to be well", async () => { const now = await hygiene(behind); return now.standing === "ok" && now; }, { timeout: 90_000, every: 1500 });
  told("the one that was behind", said);
}, { timeout: 120_000 });
await step("someone who asked to be told by webhook when a server needs attention is told", async () => {
  const list = (await nora.weft(["--json", "webhooks", "deliveries", hook], { code: 0 })).json();
  equal(list.map((d) => d.event), ["server.hygiene_alert"], "deliveries of server.hygiene_alert since a server was found to need attention");
}, { known: "nothing raises `server.hygiene_alert`: it can be subscribed to (crates/domain/src/webhook_events.rs) and no code emits it; `backup.completed` neither, as decision 0209 says" });
await close();
for (const one of [behind, kept, shut]) await one?.die();
done();
