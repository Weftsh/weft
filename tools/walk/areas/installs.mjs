// Weft put on a server, as a person does it: by the release before and then this one, by the script a control plane
// writes, by self-host.sh and by install.sh; what a release that is not Weft's leaves behind; and an agent that moves
// itself to the next release.
// Covers: install crates/application/src/{install,install_releases,agent_updates,agent_trial,uninstall,ssh_sessions}
// Covers: bins/agent/src/{ssh_keys_only,ssh_guard,ssh_guard_journal,ssh_guard_rules} crates/domain/src/ssh/{keys_only,guard_rules,guesses,lines}
// Covers: crates/application/src/server_install
// Covers: bins/agent/src/{client_roots,releases,release_check,runtime_update,runtime_service,split_runtime,nofile_limit}
// Covers: bins/control-plane/src/http/{agent_updates,join} bins/control-plane/src/{install_stamp,release_key,shell}
// Covers: crates/domain/src/{server_release,rollout,install_key} crates/ports/src/{rollouts,install_keys}
// Covers: crates/adapters/postgres/src/{rollouts,install_keys}
// Covers: crates/adapters/runc/src/{network_upgrade,network_version,service} crates/adapters/ssh tools/e2e/systemctl
// Covers: bins/cli/src/main
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { area, ask, check, done, E, equal, includes, lacks, put, quietly, repo, run, SCRATCH, step, until, weft, write } from "../lib.mjs";
import { HERE_TO_IT, Machine, released, RELEASES, THERE } from "../machine.mjs";
import { behindItsOwnCertificate, handsOnTo } from "../own-certificate.mjs";
import { ownControl, PROGRAM } from "../own-control.mjs";

area("installs", "Installing Weft on a server, and moving it to the next release", { told: true });
const [PORT, WWW, OWN, PROXY] = [4797, 4798, 4796, 4799];
const www = `http://${HERE_TO_IT}:${WWW}`;
const { start, op } = ownControl(PORT);
const database = "weft_walk_installs";
const psql = (sql, db = "postgres") => quietly(() => run("psql", ["-qAt", `postgres://weft@127.0.0.1:13432/${db}`, "-c", sql])).then((ran) => ran.out.trim());
const there = new Machine("server");
let stop = async () => {};
let id;

/** A server in C, which needs nothing beside it to run. */
const SAYS = `#include <arpa/inet.h>
#include <stdlib.h>
#include <unistd.h>
int main(void) {
  static const char said[] = "HTTP/1.1 200 OK\\r\\nContent-Length: 14\\r\\nConnection: close\\r\\n\\r\\nfrom an image\\n";
  struct sockaddr_in at = { .sin_family = AF_INET, .sin_port = htons(atoi(getenv("PORT"))) };
  char asked[8192];
  int on = 1, from = socket(AF_INET, SOCK_STREAM, 0);
  setsockopt(from, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
  if (bind(from, (struct sockaddr *)&at, sizeof at) || listen(from, 64)) return 1;
  for (int to; (to = accept(from, 0, 0)) >= 0; close(to))
    if (read(to, asked, sizeof asked) > 0) write(to, said, sizeof said - 1);
  return 1;
}
`;
const serves = (q, r) => {
  const file = path.join(RELEASES, "www", path.normalize(new URL(q.url, www).pathname));
  fs.readFile(file, (error, bytes) => (error ? r.writeHead(404).end() : r.end(bytes)));
};
/** The control plane, from `version`'s programs, naming `named` of the releases at `from` to its servers, its data kept between them. */
async function control(named, version = "0.2.0", from = www) {
  await stop();
  const program = version ? `${RELEASES}/bin/${version}/weft-control-plane` : PROGRAM;
  stop = await start("installs", {
    WEFT_LISTEN: `0.0.0.0:${PORT}`, WEFT_PUBLIC_URL: `http://${HERE_TO_IT}:${PORT}`, WEFT_DATABASE_URL: `postgres://weft@127.0.0.1:13432/${database}`,
    WEFT_RELEASES_URL: from, WEFT_RELEASE_VERSION: named,
  }, program);
}
/** Runs the install script the control plane writes for the server, there. */
async function install({ code, ...rest } = {}) {
  const script = await quietly(() => op(["servers", "install-script", id], { code: 0 }));
  const ran = await there.sh("bash -s", { stdin: script.out, shown: `weft servers install-script ${id} | bash`, timeout: 170_000, short: (out) => out.split("\n").filter((l) => /^Weft/.test(l)).join("\n"), ...rest });
  if (code !== undefined) equal(ran.code, code, `the install (${ran.all.trim().split("\n").slice(-3).join(" | ").slice(0, 400)})`);
  return ran;
}
const mine = async () => {
  const list = (await op(["--json", "servers", "list"], { code: 0 })).json();
  return (list.servers ?? list).find((s) => s.id === id);
};
const running = (version) => until(`the server to be online on ${version}`, async () => {
  const one = await mine();
  return (one?.online ?? one?.status === "online") && (one.agent_version ?? one.agent?.version ?? one.version) === version && one;
}, { timeout: 90_000, every: 1000 });
const layout = () => there.sh("cd /var/lib/weft/releases && stat -c '%U %a %n' . * && readlink current previous; ls -A | grep '^\\.' ; true");
let host;
const app = () => ask(`http://${host}/`, { to: `${THERE}:80` });

await step("a server is made to install on, and the releases are served", async () => {
  released();
  await there.start();
  http.createServer(serves).listen(WWW, HERE_TO_IT).unref();
  await psql(`DROP DATABASE IF EXISTS ${database} WITH (FORCE)`);
  await psql(`CREATE DATABASE ${database}`);
  await repo("in-site", { "vercel.json": { outputDirectory: "public" }, "public/index.html": "installed\n" });
});
const ready = fs.existsSync(`${there.at}/pid`);
const from = ready && fs.existsSync(`${RELEASES}/www/v0.1.0`) ? "0.1.0" : "0.2.0";
await step("the release before is installed by the script its own control plane wrote, and serves an app", async () => {
  released();
  await control(from, from);
  id = (await op(["--json", "servers", "connect", THERE], { code: 0 })).json();
  id = id.id ?? id.server?.id;
  await install({ code: 0 });
  await until("the server to be online", async () => { const one = await mine(); return one?.online ?? one?.status === "online"; });
  // The stand-in for GitHub, which a server's own settings name.
  await there.sh(`echo WEFT_GIT_BASE=http://${HERE_TO_IT}:4701 >> /etc/weft/agent.env; was=$(cat /run/weft-systemctl/weft-agent.main); systemctl restart weft-agent; for p in $was; do while kill -0 $p 2>/dev/null && ! grep -q '^State:.Z' /proc/$p/status; do sleep 0.2; done; done`, { shown: "the stand-in for GitHub named in /etc/weft/agent.env, and the agent restarted" });
  await op("projects create in-site --repo acme/in-site", { code: 0 });
  await op("deploy in-site", { code: 0 });
  await until("the deployment to be ready", async () => /ready|production/.test((await op("deployments list in-site")).out), { timeout: 60_000 });
  host = new URL((await op("--json projects get in-site", { code: 0 })).json().url).host;
  await until("the app to answer there", async () => (await app()).status === 200);
  includes((await app()).text, "installed");
  await layout();
});
await step("this release installed over it: the app answers all the while, and the releases are the weft user's", async () => {
  released();
  await control("0.2.0");
  let [asked, missed, on] = [0, [], true];
  const asking = quietly(async () => {
    while (on) {
      const got = await app().catch((error) => ({ status: String(error.message ?? error) }));
      asked += 1;
      if (got.status !== 200) missed.push(got.status);
      await new Promise((yes) => setTimeout(yes, 100));
    }
  });
  // As a server's operator adds to both files of settings, which this install writes afresh: it names what it left out.
  await there.sh("echo WEFT_TRUSTED_PROXIES=10.9.8.0/24 >> /etc/weft/router.env");
  const told = (await install({ code: 0 })).all;
  await running("0.2.0");
  on = false;
  await asking;
  for (const [name, reads] of [["WEFT_GIT_BASE", "agent"], ["WEFT_TRUSTED_PROXIES", "router"]])
    includes(told, `left out of /etc/weft/${reads}.env, which every install writes afresh: ${name}. Add again what you still want, then: systemctl restart weft-${reads}\n`);
  for (const value of [`${HERE_TO_IT}:4701`, "10.9.8.0/24"]) lacks(told, value, "what the install says");
  check(asked > 20, `it was asked ${asked} times only`);
  write(`asked all along, it missed ${missed.length}`);
  // A router from a release that could not hand itself over is started again: a moment, as every install before it.
  check(missed.length < 30, `${missed.length} of ${asked} visitors were not answered: ${[...new Set(missed)].join(", ")}`);
  const said = await layout();
  lacks(said.out, /^root/m, "what stands in the releases' folder");
  await there.sh("ps -eo user:20,args | grep -E '/weft-(agent|router)|weft-runtime' | grep -v grep | sort -u; stat -c '%U:%G %a %n' /etc/weft /etc/weft/*");
}, { guarded: true });
await step("a Dockerfile is built and served there, its builds on the server's own disk as on any other", async () => {
  released();
  const on = await there.sh("findmnt -no FSTYPE -T /var/lib/weft; setpriv --reuid weft --regid weft --init-groups sh -c 'exec 3<>/dev/fuse' && echo weft opens /dev/fuse");
  equal(on.out.trim().split("\n"), ["ext4", "weft opens /dev/fuse"], "what its data folder is on, and what a build opens");
  // All the image holds, so that nothing is asked of a registry.
  const folder = `${SCRATCH}/in-image`;
  put(folder, { Dockerfile: 'FROM scratch\nCOPY --chmod=0755 say /say\nCMD ["/say"]\n', "say.c": SAYS });
  equal((await quietly(() => run("cc", ["-static", "-o", `${folder}/say`, `${folder}/say.c`]))).code, 0, "making the program it serves with");
  await op("projects create in-image --repo acme/in-image", { code: 0 });
  const asked = (await op(["--json", "deploy", "in-image", "--folder", folder], { code: 0 })).json();
  const { id: made } = asked.deployment ?? asked;
  const one = await until("its deployment to end", async () => (await op("--json deployments list in-image", { code: 0 })).json().find((d) => d.id === made && /^(ready|failed)$/.test(d.status)), { timeout: 120_000 });
  equal([one.status, one.error ?? ""], ["ready", ""], "its deployment");
  const named = new URL((await op("--json projects get in-image", { code: 0 })).json().url).host;
  await until("the image to answer there", async () => (await ask(`http://${named}/`, { to: `${THERE}:80` })).text === "from an image\n");
});
await step("a release signed with another key, one whose archive was swapped, and one with no signature install nothing", async () => {
  released();
  for (const [version, words] of [["0.2.2", "is not signed with Weft's release key: nothing was installed"], ["0.2.3", "nothing was installed"], ["0.2.4", "has no SHA256SUMS.sig"]]) {
    await control(version);
    includes((await install({ code: 1 })).all, words, version);
  }
  const said = await layout();
  lacks(said.out, /0\.2\.[234]/, "the releases");
  equal((await app()).status, 200, "the app, still");
}, { guarded: true });
await step("an agent told of a release that is not Weft's stays on its own, and the rollout stops and says why", async () => {
  released();
  await control("0.2.2");
  const halted = await until("the rollout to halt", async () => { const ran = await op("agents rollout"); return /halted/.test(ran.out) && ran; }, { timeout: 90_000 });
  await op("agents rollout");
  includes(halted.out, "not signed with Weft's release key");
  await control("0.2.0");
  await running("0.2.0");
}, { guarded: true });
await step("where a link leads out of the releases folder, an install stops, and root writes nothing at its end", async () => {
  released();
  await there.sh("mkdir -m 0755 /srv/theirs && mv /var/lib/weft/releases /var/lib/weft/kept && ln -s /srv/theirs /var/lib/weft/releases && chown -h weft: /var/lib/weft/releases");
  const ran = await install();
  check(ran.code !== 0, "it installed through the link");
  includes(ran.all, "Permission denied");
  equal((await there.sh("find /srv/theirs -mindepth 1")).out, "", "what root wrote there");
  await there.sh("rm /var/lib/weft/releases && mv /var/lib/weft/kept /var/lib/weft/releases && systemctl start weft-agent");
  await install({ code: 0 });
  await running("0.2.0");
}, { guarded: true });
await step("the agent moves itself to the next release, behind a certificate that only its SSL_CERT_FILE knows, keeping the one before, and no visitor is refused", async () => {
  released();
  const own = await behindItsOwnCertificate(OWN, serves);
  await there.sh("cat > /etc/weft-ca.crt && echo SSL_CERT_FILE=/etc/weft-ca.crt >> /etc/weft/agent.env && systemctl restart weft-agent", { stdin: fs.readFileSync(`${E}/ca/ca.pem`, "utf8"), shown: "the proxy's authority named in /etc/weft/agent.env (SSL_CERT_FILE), and the agent restarted" });
  // Its runtime service was installed to take releases over plain HTTP, which shows no certificate: a real server's are GitHub's.
  await there.sh(`sed -i 's|^Environment=WEFT_RELEASES=.*|Environment=WEFT_RELEASES=${own}|' /etc/systemd/system/weft-runtime.service && grep -c '^Environment=WEFT_RELEASES=https:' /etc/systemd/system/weft-runtime.service && systemctl daemon-reload && systemctl restart weft-runtime`, { shown: "its runtime service told to take releases there too, and nothing of the certificate" });
  await control("0.2.1", "0.2.0", own);
  let [asked, missed, on] = [0, [], true];
  const asking = quietly(async () => {
    while (on) {
      const got = await app().catch((error) => ({ status: String(error.message ?? error) }));
      asked += 1;
      if (got.status !== 200) missed.push(got.status);
      await new Promise((yes) => setTimeout(yes, 100));
    }
  });
  await running("0.2.1");
  await until("the router to follow", async () => /weft-router$/m.test((await there.sh("readlink /proc/[0-9]*/exe | grep 0.2.1/weft-router")).out), { timeout: 60_000 });
  on = false;
  await asking;
  write(`asked all along, it missed ${missed.length}`);
  equal(missed.length, 0, `visitors not answered of ${asked} (${[...new Set(missed)].join(", ")})`);
  await layout();
  // It looks once a minute at which release the agent runs.
  await until("the runtime service to follow", async () => (await there.sh("readlink /usr/local/lib/weft/runtime/current")).out.trim() === "0.2.1", { timeout: 100_000, every: 2000 });
  await op("agents rollout");
});
await step("the agent takes its work from a control plane behind a certificate that only its SSL_CERT_FILE knows, and from none once that line is gone", async () => {
  released();
  let through = 0;
  const proxy = await behindItsOwnCertificate(PROXY, handsOnTo(PORT, () => { through += 1; }));
  const settings = (edit, shown) => there.sh(`sed -i '${edit}' /etc/weft/agent.env && systemctl restart weft-agent`, { shown });
  await settings(`s|^WEFT_CONTROL_PLANE=.*|WEFT_CONTROL_PLANE=${proxy}|`, "the control plane named where that proxy answers, and the agent restarted");
  await until("the agent to call through the proxy", async () => through > 0, { timeout: 60_000 });
  const folder = `${SCRATCH}/in-proxied`;
  put(folder, { "vercel.json": '{ "outputDirectory": "public" }\n', "public/index.html": "through the proxy\n" });
  await op(["deploy", "in-site", "--folder", folder], { code: 0 });
  await until("the app to answer with what came through the proxy", async () => (await app()).text === "through the proxy\n", { timeout: 60_000 });
  await settings("/^SSL_CERT_FILE=/d", "the line with SSL_CERT_FILE taken out, and the agent restarted");
  // What the agent before it had under way ends first.
  await until("the agent to refuse the certificate", async () => /invalid peer certificate: UnknownIssuer/.test((await quietly(() => there.sh("tail -n 5 /var/log/weft-agent.log"))).out), { timeout: 60_000 });
  const before = through;
  await new Promise((yes) => setTimeout(yes, 7000));
  equal(through, before, "what was asked through the proxy since");
  equal((await app()).status, 200, "the app, all the same");
  await there.sh("echo SSL_CERT_FILE=/etc/weft-ca.crt >> /etc/weft/agent.env");
  await settings(`s|^WEFT_CONTROL_PLANE=.*|WEFT_CONTROL_PLANE=http://${HERE_TO_IT}:${PORT}|`, "both as they were, and the agent restarted");
  await running("0.2.1");
}, { guarded: true, timeout: 170_000 });
await step("a control plane built without Weft's release key says so as it starts, and in the script it writes", async () => {
  released();
  await control("0.2.0", "plain");
  const log = fs.readFileSync(`${E}/walk/cp-installs.log`, "utf8");
  includes(log, /WEFT_RELEASE_PUBLIC_KEY|release key/, "what it says as it starts");
  write(log.split("\n").filter((l) => /release key|RELEASE_PUBLIC_KEY/.test(l)).slice(0, 3).join("\n"));
  const script = await quietly(() => op(["servers", "install-script", id], { code: 0 }));
  includes(script.out, "this script was made without Weft's release key", "the script");
}, { guarded: true });
// Beside the next step, which is guarded and tells its name alone: what goes wrong with this sshd is told.
let enters;
await step("a real sshd there takes walker's password and Weft's key, and starts again when it is told to", async () => {
  released();
  // A real sshd. There is no systemd there: what the command asks of the journal and of systemctl is answered from
  // sshd's own log and with its signal, by stand-ins that go as the last of these steps ends. Each line of the log begins
  // with when it was said, for the command to ask whether anything changed since (`date` has no %6N in Ubuntu 26.04).
  // On GitHub's runners sshd called the owner or mode of walker's authorized_keys bad under a umask of 022 too, and why is
  // not known. So the mode is set by itself, which holds over a folder's default ACL as well, and a refusal shows both.
  const made = await there.sh(`set -e
command -v sshd > /dev/null || DEBIAN_FRONTEND=noninteractive apt-get install -y -qq openssh-server > /tmp/sshd-apt.log 2>&1 || { tail -n 4 /tmp/sshd-apt.log; exit 1; }
umask 022; mkdir -p /run/sshd /tmp/keys && ssh-keygen -A > /dev/null
printf 'Include /etc/ssh/sshd_config.d/*.conf\\nPasswordAuthentication yes\\nUsePAM yes\\nPidFile /run/walk-sshd.pid\\nPort 2222\\n' > /etc/ssh/sshd_config
rm -f /etc/ssh/sshd_config.d/*
# From 9.8 on sshd shuts out by itself, for some seconds, who fails to sign in: that would be taken for Weft's doing.
! sshd -T -o PerSourcePenalties=no > /dev/null 2>&1 || echo 'PerSourcePenalties no' >> /etc/ssh/sshd_config
useradd -m -s /bin/bash -G sudo walker && echo walker:walked-in-here | chpasswd
for k in owner weft; do ssh-keygen -q -t ed25519 -N '' -C $k -f /tmp/keys/$k; done
install -d -m 700 -o walker /home/walker/.ssh
{ cat /tmp/keys/owner.pub; sed 's/ weft$/ weft@srv_1/' /tmp/keys/weft.pub; } > /home/walker/.ssh/authorized_keys
chown walker /home/walker/.ssh/authorized_keys
chmod 600 /home/walker/.ssh/authorized_keys && chmod go-w /home/walker
cat > /usr/local/sbin/journalctl <<'END'
#!/bin/sh
for word; do case $word in --after-cursor=*) after=\${word#*=} ;; esac; done
sed 's/["\\\\]//g; s/\\r$//' /var/log/walk-sshd.log | { n=0; while read -r at line; do
  n=$((n + 1)); [ "$n" -le "\${after:-0}" ] || printf '{"__CURSOR":"%s","_COMM":"sshd","_UID":"0","__REALTIME_TIMESTAMP":"%s","MESSAGE":"%s"}\\n' "$n" "$at" "$line"
done; }
END
printf '#!/bin/sh\\n[ "$1" = try-reload-or-restart ] && kill -HUP "$(cat /run/walk-sshd.pid)" && sleep 1\\n' > /usr/local/sbin/systemctl
printf '#!/bin/sh\\necho walked-in-here\\n' > /tmp/keys/say; printf '#!/bin/sh\\necho a-guess\\n' > /tmp/keys/guess
chmod 755 /usr/local/sbin/journalctl /usr/local/sbin/systemctl /tmp/keys/say /tmp/keys/guess
rm -f /run/walk-sshd.pid
setsid bash -c '"$0" -D -e -p 2222 2>&1 | while read -r line; do echo "\${EPOCHREALTIME/[.,]/} $line"; done >> /var/log/walk-sshd.log' "$(command -v sshd)" < /dev/null > /dev/null 2>&1 &
for i in $(seq 100); do [ -s /run/walk-sshd.pid ] && exit 0; sleep 0.1; done
tail -n 4 /var/log/walk-sshd.log; exit 1`, { shown: "an sshd that takes passwords, and walker, who may use sudo, with two keys: the owner's and Weft's", timeout: 100_000 });
  equal(made.code, 0, `the sshd (${made.all.trim().slice(-300)})`);
  const how = "-p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=10";
  const by = {
    password: "-o PubkeyAuthentication=no -o NumberOfPasswordPrompts=1",
    "Weft's key": "-i /tmp/keys/weft -o IdentitiesOnly=yes -o PreferredAuthentications=publickey",
    "the owner's key": "-i /tmp/keys/owner -o IdentitiesOnly=yes -o PreferredAuthentications=publickey",
  };
  // From the address it goes to, as the server calls itself.
  const signIn = (way, at = "127.0.0.1", says = "say") => there.sh(`ssh ${how} ${by[way]} walker@${at} echo in`, { env: { SSH_ASKPASS: `/tmp/keys/${says}`, SSH_ASKPASS_REQUIRE: "force" }, shown: `ssh walker@${at}, by ${way}` });
  const has = async (way, when) => {
    const [from, ran] = [Date.now(), await signIn(way)];
    const log = ran.out.trim() === "in" ? "" : (await there.sh("id -u walker; stat -c '%a %u:%g %n' /home /home/walker /home/walker/.ssh /home/walker/.ssh/authorized_keys; grep -i refused /var/log/walk-sshd.log | tail -n 1; tail -n 3 /var/log/walk-sshd.log")).out;
    equal(ran.out.trim(), "in", `${way} ${when}, after ${Date.now() - from} ms (${ran.all.trim().slice(-200)}; sshd: ${log.trim().slice(0, 700)})`);
  };
  await has("password", "signs in");
  await has("Weft's key", "signs in");
  includes((await there.sh("/usr/local/sbin/journalctl")).out, "Accepted publickey for walker", "what the journal has");
  const told = await there.sh("/usr/local/sbin/systemctl try-reload-or-restart ssh.service");
  equal(told.code, 0, `the code of the reload (${told.all.trim().slice(-300)})`);
  await has("password", "signs in after a reload");
  enters = async (...way) => (await signIn(...way)).out.trim() === "in";
});
await step("five wrong SSH passwords shut an address out there once root turned that on, no other address, and until root turns it off", async () => {
  released();
  check(enters, "no sshd stands there");
  const choose = (word) => there.sh(`echo ${word} > /etc/weft/ssh-guard`);
  const report = () => there.sh("cat /run/weft-runtime/ssh-guard.json");
  const says = (what, on, blocked) => until(what, async () => (await report()).out.includes(`"on":${on},"blocked":${blocked},`), { timeout: 40_000, every: 1000 });
  await says("nothing to be blocked before root says so", false, 0);
  await choose("on");
  await says("the guard to be on", true, 0);
  const guesses = await Promise.all(Array.from({ length: 5 }, () => enters("password", THERE, "guess")));
  check(!guesses.includes(true), "a wrong password signs in");
  await says("the address that guessed to be blocked", true, 1);
  const knocks = (at) => there.sh(`timeout 3 bash -c ': < /dev/tcp/${at}/2222'`);
  equal([(await knocks(THERE)).code, (await knocks("127.0.0.1")).code], [124, 0], "no answer to the address that guessed, and one to another");
  check(await enters("password"), "another address signs in all the while");
  await choose("off");
  await says("the guard to be off", false, 0);
  check(await enters("password", THERE), "the address that guessed signs in once root turned it off");
  await there.sh("rm /etc/weft/ssh-guard");
}, { guarded: true, timeout: 170_000 });
await step("root turns SSH passwords off there once a key of the owner's has signed in, Weft's key alone not being enough, and on again", async () => {
  released();
  check(enters, "no sshd stands there");
  const password = () => enters("password");
  const owner = () => enters("the owner's key");
  const command = (word) => there.sh(`weft-ssh-keys-only ${word}`);
  const refused = await command("on");
  equal(refused.code, 1, "its code with Weft's key alone");
  includes(refused.all, "Weft's own key", "why it refuses");
  check(await password(), "a password signs in after the refusal");
  check(await owner(), "the owner's key signs in");
  const line = (edit) => there.sh(`sed -i '${edit}' /home/walker/.ssh/authorized_keys`, { shown: `sed '${edit}' on walker's authorized_keys` });
  await line("s/.* owner$/# &/");
  equal((await command("on")).code, 1, "its code while the owner's key is commented out");
  check(await password(), "a password signs in after that refusal");
  await line("s/^# //");
  const changed = await command("on");
  equal(changed.code, 1, "its code before the owner's key signed in again");
  includes(changed.all, "authorized_keys was changed after that", "why it refuses");
  check(await owner(), "the owner's key signs in again");
  const folder = (mode) => there.sh(`chmod ${mode} /home/walker/.ssh`);
  await folder(600);
  equal((await command("on")).code, 1, "its code while walker cannot enter their .ssh");
  check(!(await owner()), "sshd finds no key there");
  check(await password(), "a password signs in all the same");
  await folder(700);
  const on = await command("on");
  equal(on.code, 0, `its code once the owner's key signed in (${on.all.trim().slice(0, 300)})`);
  includes(on.out, "Keep this connection open, and try a second one now", "what it says");
  check(!(await password()), "no password signs in now");
  check(await owner(), "the owner's key still signs in");
  includes((await command("status")).out, "SSH passwords are off", "its status");
  equal((await command("off")).code, 0, "the code of off");
  check(await password(), "a password signs in again");
  await there.sh("kill $(cat /run/walk-sshd.pid); rm -f /usr/local/sbin/journalctl /usr/local/sbin/systemctl; rm -rf /tmp/keys; userdel -r walker 2> /dev/null", { shown: "that sshd, walker and the stand-ins go" });
}, { guarded: true, timeout: 170_000 });
await step("uninstalled, nothing of Weft's is left there but what is said", async () => {
  released();
  await there.sh("weft-uninstall < /dev/null", { timeout: 100_000 });
  const left = await there.sh("ls -d /var/lib/weft /etc/weft /usr/local/lib/weft /usr/local/bin/weft* /etc/systemd/system/weft-*.service; id weft; pgrep -af 'weft-(agent|router)'; true");
  lacks(left.out, /weft/, "what is left");
  await stop();
});
const hosted = { WEFT_ADDRESS: THERE, WEFT_DATABASE_URL: `postgres://weft@${HERE_TO_IT}:13432/weft_walk_selfhost`, WEFT_RELEASES_URL: www };
const selfHost = (version, more = {}) => there.sh(`curl -fsSL ${www}/v${version}/self-host.sh | ${more.change ?? "cat"} | bash`, { env: { ...hosted, ...more.env }, timeout: 170_000 });
await step("self-host.sh installs nothing from a release that is not signed by the key it came with, or without one", async () => {
  released();
  await psql("DROP DATABASE IF EXISTS weft_walk_selfhost WITH (FORCE)");
  await psql("CREATE DATABASE weft_walk_selfhost");
  const lost = `sed 's/${fs.readFileSync(`${RELEASES}/weft.pub`, "utf8").trim()}/@WEFT_RELEASE_PUBLIC_KEY@/'`;
  for (const [version, words, more] of [["0.2.2", "is not signed with Weft's release key: nothing was installed"], ["0.2.3", "nothing was installed"], ["0.2.4", "has no SHA256SUMS.sig"], ["0.2.0", "without Weft's release key", { change: lost }], ["0.2.0", "is not signed with Weft's release key", { env: { WEFT_RELEASE_PUBLIC_KEY: "00".repeat(32) } }]]) {
    const ran = await selfHost(version, more);
    check(ran.code !== 0, `${version} was installed`);
    includes(ran.all, words, version);
  }
  equal((await there.sh("ls /usr/local/bin/weft-control-plane /var/lib/weft 2>/dev/null; true")).out, "", "what was installed");
}, { guarded: true });
await step("self-host.sh puts a control plane, an agent and a router there, which answer; run again, it keeps the token and the data", async () => {
  released();
  equal((await selfHost("0.2.0")).code, 0, "self-host.sh");
  const token = (await quietly(() => there.sh("cat /etc/weft/token"))).out.trim();
  const base = `http://${THERE}:4700`;
  const own = (args) => weft(args, { token, as: "its owner", api: base, env: { NO_PROXY: THERE, no_proxy: THERE } });
  equal((await ask(`${base}/`)).status, 200, "its dashboard");
  await there.sh("stat -c '%U:%G %a %n' /etc/weft /etc/weft/*; ps -eo user:20,comm | grep weft | sort -u");
  await until("its own server to be online", async () => /online/.test((await own("servers list")).out), { timeout: 60_000 });
  await own("servers list");
  await own("projects create kept --repo acme/in-site");
  equal((await selfHost("0.2.1")).code, 0, "self-host.sh again");
  equal((await quietly(() => there.sh("cat /etc/weft/token"))).out.trim(), token, "the token, after");
  await until("it to answer again", async () => (await own("projects list")).code === 0);
  includes((await own("projects list")).out, "kept");
  await there.sh("weft-uninstall < /dev/null; stat -c '%U:%G %a %n' /etc/weft /etc/weft/*", { timeout: 100_000 });
  equal((await ask(`${base}/`)).status, 200, "its control plane, once this server is no longer one of its");
}, { guarded: true });
await step("install.sh puts weft in a folder of the person's, from a release signed by the key it came with alone", async () => {
  released();
  const home = `${SCRATCH}/installs-home`;
  fs.rmSync(home, { recursive: true, force: true });
  const cli = (version, env = {}, change = "cat") => run("sh", ["-c", `curl -fsSL ${www}/v${version}/install.sh | ${change} | sh`], { env: { HOME: home, WEFT_RELEASES_URL: www, WEFT_INSTALL_DIR: `${home}/bin`, NO_PROXY: "*", no_proxy: "*", ...env }, shown: `curl -fsSL ${www}/v${version}/install.sh | ${change.slice(0, 5) === "cat" ? "" : "(its key lost) | "}sh` });
  for (const [version, words] of [["0.2.2", "not signed"], ["0.2.3", "nothing was installed"], ["0.2.4", "SHA256SUMS.sig"]]) {
    const ran = await cli(version);
    check(ran.code !== 0, `${version} was installed`);
    includes(ran.all, words, version);
  }
  const lost = await cli("0.2.0", {}, `sed 's/${fs.readFileSync(`${RELEASES}/weft.pub`, "utf8").trim()}/@WEFT_RELEASE_PUBLIC_KEY@/'`);
  check(lost.code !== 0, "a script that lost its key installed");
  equal(fs.existsSync(`${home}/bin/weft`), false, "whether weft is there");
  equal((await cli("0.2.0")).code, 0, "install.sh");
  includes((await run(`${home}/bin/weft`, ["--version"])).out, "0.2.0");
}, { guarded: true });
await stop();
if (ready) await quietly(() => there.stop());
done();
