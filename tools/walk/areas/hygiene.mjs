// Server Hygiene & Patch Status (decision 0212): three servers whose files are made up here, one kept well, one behind
// and one that says too little; what the CLI, an agent and the dashboard say of each, and that none of it stops a deploy.
// Covers: crates/*/src/hygiene crates/domain/src/hygiene_apt bins/agent/src/hygiene bins/control-plane/src/http/hygiene
// Covers: crates/adapters/postgres/src/hygiene web/dashboard/src/server-hygiene
// Covers: crates/domain/src/disk_floor bins/agent/src/{disk_floor,filled} bins/cli/src/diagnose
import fs from "node:fs";
import path from "node:path";
import { address, area, check, deploy, done, E, equal, Failed, includes, quietly, repo, run, sleep, step, until, write } from "../lib.mjs";
import { close, person, settled, shot, sideways, signIn, words } from "../browser.mjs";
import { agentWith } from "../over-mcp.mjs";
import { newcomer, server } from "../team.mjs";

area("hygiene", "Server Hygiene & Patch Status: what is said of a server kept well, one behind and one that says too little", { told: true });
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
/** What the webhook was told so far. */
const deliveries = async () => (await quietly(() => nora.weft(["--json", "webhooks", "deliveries", hook], { code: 0 }))).json();
/** A disk of its own for the server kept well, to fill without filling this machine's: what is only set aside there takes no room here. */
const DISK = `${E}/data-p`;
async function ownDisk() {
  fs.mkdirSync(DISK, { recursive: true });
  for (const [program, ...args] of [["truncate", "-s", "4G", `${E}/walk/disk-p`], ["mkfs.ext4", "-q", "-F", "-m", "0", `${E}/walk/disk-p`], ["mount", "-o", "loop", `${E}/walk/disk-p`, DISK]]) {
    const made = await quietly(() => run(program, args));
    equal(made.code, 0, `${program} (${made.out})`);
  }
}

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
  await ownDisk();
  kept = await server(nora, { name: "p", address: "127.0.0.16", host: host("p"), env: { WEFT_DISK_FLOOR: "10" } });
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
  const list = (await nora.weft("servers list", { code: 0 })).out;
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
  const said = await words(page);
  equal(said.split("You own your servers' security").length - 1, 1, "times the page says whose the servers' security is");
  includes(said, "12 security updates", "the page");
  await shot(page, "hygiene-servers-1280");
  await page.setViewportSize({ width: 375, height: 812 });
  await settled(page);
  equal(await sideways(page), 0, "pixels it scrolls sideways at 375");
  await shot(page, "hygiene-servers-375");
  equal(page.met, [], "what went wrong in the browser");
  await page.context().close();
});
await step("with SSH passwords on, a server says whether guessing is blocked, and weft servers diagnose by how many addresses", async () => {
  for (const [guard, summary, line] of [
    [{ on: false, blocked: 0 }, "SSH passwords on, guessing not blocked by Weft", "Weft is not blocking SSH guessing."],
    [{ on: true, blocked: 3 }, "SSH passwords on", "SSH guessing is blocked: 3 addresses when it last reported."],
  ]) {
    await behind.stop(["running"]);
    behind.host = host("o", { "etc/ssh/sshd_config.d/00-walk.conf": "PasswordAuthentication yes\n", "run/weft-runtime/ssh-guard.json": JSON.stringify({ ...guard, written_at: Date.now() }) });
    await behind.starts();
    const said = await until("what it says of guessing", async () => { const now = await hygiene(behind); return now.ssh_guard?.on === guard.on && now; }, { timeout: 90_000, every: 1500 });
    told("the one with passwords on", said);
    equal([said.standing, said.summary, said.ssh_guard], ["attention", `0 security updates, ${summary}`, guard], "what is said of it");
    includes((await nora.weft(["servers", "diagnose", behind.id], { code: 0, short: (out) => out.split("\n").filter((l) => /guessing|Hygiene/.test(l)).join("\n") })).out, line, "weft servers diagnose");
  }
}, { timeout: 240_000 });
await step("updated and restarted, the server that was behind is said to be ok", async () => {
  await behind.stop(["running"]);
  behind.host = host("o");
  await behind.starts();
  const said = await until("it to be well", async () => { const now = await hygiene(behind); return now.standing === "ok" && now; }, { timeout: 90_000, every: 1500 });
  told("the one that was behind", said);
}, { timeout: 120_000 });
await step("someone who asked to be told by webhook when a server needs attention is told", async () => {
  // Whether it was tried yet is by when the half minute between two rounds of deliveries ended: the recording has its event alone.
  const list = (await nora.weft(["--json", "webhooks", "deliveries", hook], { code: 0, short: (out) => JSON.parse(out).map((d) => d.event).join("\n") })).json();
  equal(list.map((d) => d.event), ["server.hygiene_alert"], "deliveries of server.hygiene_alert since a server was found to need attention");
});
await step("a server whose disk fills is said to need attention before its agent acts at the floor, and weft servers diagnose says how full it is", async () => {
  const room = (await hygiene(kept)).disk;
  check(room.space_used_percent < 80 && room.keeps_free_percent === 10, `its disk before: ${JSON.stringify(room)}`);
  await kept.stop(["running"]);
  // Sixteen parts of a hundred left free: under twice the floor of ten, and above it.
  const { blocks, bavail, bsize } = fs.statfsSync(DISK);
  const filled = await quietly(() => run("fallocate", ["-l", String((bavail - Math.floor(blocks * 0.16)) * bsize), `${DISK}/filled`]));
  equal(filled.code, 0, `fallocate (${filled.out})`);
  await kept.starts();
  const said = await until("it to need attention", async () => { const now = await hygiene(kept); return now.standing === "attention" && now; }, { timeout: 90_000, every: 1500 });
  told("the one whose disk fills", said);
  const { space_used_percent: used } = said.disk;
  check(used >= 80 && used <= 90, `the space used: ${used}%`);
  equal(said.summary, `0 security updates, disk ${used}% full`, "its summary");
  includes((await nora.weft("servers list", { code: 0 })).out, `disk ${used}% full`, "weft servers list");
  includes((await nora.weft(["servers", "diagnose", kept.id], { code: 0, short: (out) => out.split("\n").filter((l) => /disk is|Hygiene/.test(l)).join("\n") })).out, `Its disk is ${used}% full.`, "weft servers diagnose");
  // The server that was behind had its own before: one for each server that begins to need attention.
  const sent = await until("a second delivery", async () => { const list = await deliveries(); return list.length > 1 && list; }, { timeout: 30_000 });
  equal(sent.map((d) => [behind, kept].find((one) => d.msg_id.includes(one.id))?.id).sort(), [behind.id, kept.id].sort(), "the servers the webhook was told of");
}, { timeout: 150_000 });
/** Answers, and keeps a file of 1 MiB in its folder when asked for /keep. */
const KEEPER = `import http.server, os
class Keeper(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/keep":
            with open("kept-%d" % len(os.listdir(".")), "wb") as kept: kept.write(b"x" * (1 << 20))
        self.send_response(200); self.end_headers(); self.wfile.write(b"here")
    def log_message(self, *said): pass
http.server.ThreadingHTTPServer(("", int(os.environ["PORT"])), Keeper).serve_forever()
`;
/** Swaps what two paths name in one call (RENAME_EXCHANGE, which node has not): at no moment is either not there. */
const EXCHANGE = `import ctypes, os, sys
libc = ctypes.CDLL(None, use_errno=True)
one, other = map(os.fsencode, sys.argv[1:])
sys.exit(libc.renameat2(-100, one, -100, other, 2) and os.strerror(ctypes.get_errno()))
`;
await step("on a nearly full disk, an app that wrote nothing runs on after its server could not look at its folder once, and is stopped when it writes", async () => {
  // Of the two servers with the most room, the one whose disk is its own is to take the app.
  await nora.weft(["servers", "drain", shut.id], { code: 0 });
  await repo("hy-keeper", { Procfile: "web: python3 server.py\n", "server.py": KEEPER });
  await nora.weft("projects create hy-keeper --repo acme/hy-keeper", { code: 0 });
  await deploy("hy-keeper", [], { token: nora.token, as: "hy-nora" });
  const at = await address("hy-keeper", { token: nora.token, as: "hy-nora" });
  let last;
  const answers = (path = "/") => quietly(async () => (last = await kept.visit(at, path)).status);
  /** `until`, which where it runs out says what the app last answered and which server holds it. */
  const untilIt = (what, held, options) => until(what, held, options).catch(async (error) => {
    const holds = (await quietly(all).catch(() => [])).filter((s) => s.apps?.includes("hy-keeper"));
    const names = holds.map((s) => `${s.id} (${[behind, kept, shut].find((one) => one.id === s.id)?.name}, ${s.status})`);
    throw new Failed(`${error.message}; last answered ${last?.status}: ${last?.text.replace(/<style[^]*?<\/style>|<[^>]+>/g, " ").replace(/\s+/g, " ").trim().slice(0, 300)}; hy-keeper is on ${names.join(" and ") || "no server"}`);
  });
  await untilIt("the app to answer", async () => (await answers()) === 200, { timeout: 30_000 });
  // An agent that starts has measured nothing yet: what the app keeps before that is no growth to it.
  await kept.stop(["running"]);
  equal(await answers("/keep"), 200, "the app, asked to keep a file");
  fs.rmSync(`${DISK}/filled`);
  const { blocks, bavail, bsize } = fs.statfsSync(DISK);
  const filled = await quietly(() => run("fallocate", ["-l", String((bavail - Math.floor(blocks * 0.05)) * bsize), `${DISK}/filled`]));
  equal(filled.code, 0, `fallocate (${filled.out})`);
  // A look that finds no folder counts nothing, and what is there at the next is growth: none may come upon it half
  // swapped. So it is taken away while no agent looks, and put back in one call.
  const [project] = fs.readdirSync(`${DISK}/builds`);
  const [build] = fs.readdirSync(`${DISK}/builds/${project}`, { withFileTypes: true }).filter((one) => one.isDirectory());
  const folder = `${DISK}/builds/${project}/${build.name}`;
  // A file in its place cannot be opened as a folder, as on an I/O error; the app has its own open all along.
  fs.renameSync(folder, `${DISK}/away`);
  fs.writeFileSync(folder, "no folder");
  await kept.starts();
  await until("its agent to say that a look failed", async () => kept.said().includes("cannot tell what an app wrote in its folder"), { timeout: 60_000 });
  const back = await quietly(() => run("python3", ["-c", EXCHANGE, `${DISK}/away`, folder]));
  equal(back.code, 0, `the folder put back (${back.out})`);
  // Time for a look or two, which must not stop it: on a slow machine there may be none yet, and that fails nothing.
  await sleep(2500);
  equal(await answers(), 200, "the app, which wrote nothing since");
  // It writes until it is stopped: what it wrote before the first look that works is no growth.
  await untilIt("the app that wrote to be stopped", async () => { await answers("/keep"); return (await answers()) === 503; }, { timeout: 60_000, every: 2500 });
}, { timeout: 240_000 });
await close();
for (const one of [behind, kept, shut]) await one?.die();
await quietly(() => run("umount", ["--lazy", DISK]));
done();
