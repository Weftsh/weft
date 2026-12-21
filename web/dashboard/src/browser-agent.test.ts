// Which of the dashboard's buttons an AI agent in the browser may press (decision 0042). It reads what anyone can
// write on the page, a commit's message or a line of an app's log, so what gives someone or something access, and what
// removes a thing or moves production, is a person's: the button carries `data-agent-confirm`, and `allowStep` in
// `@weft/ui` refuses the step. Every operation the dashboard sends that changes something is named here once, so a
// new one is put on one side or the other as it is written.

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

import { OPERATIONS } from "@weft/sdk";

/** Lets someone, or something, reach what the team has: marked, each with what it gives. */
const GIVES_ACCESS = [
  "access.allow",
  "alerts.add",
  "bypass.create",
  "clouds.connect",
  "env.copy_from",
  "env.export",
  "members.add",
  "servers.connect",
  "share.create",
  "storage.connect",
  "tokens.create",
];

/** Removes something, shuts someone out or moves what production serves: marked, or asked for by its name. */
const TAKES_AWAY = [
  "access.deny",
  "access.private",
  "access.protect_production",
  "alerts.remove",
  "app_key.rotate",
  "bypass.revoke",
  "clouds.disconnect",
  "deployments.promote",
  "domains.remove",
  "edge.disable",
  "env.unset",
  "firewall.allow",
  "firewall.block",
  "firewall.cloudflare",
  "firewall.limit",
  "firewall.remove",
  "members.remove",
  "networks.add",
  "networks.delete",
  "networks.previews_reach_production",
  "networks.remove",
  "projects.delete",
  "projects.rollback",
  "servers.destroy",
  "servers.drain",
  "servers.remove",
  "servers.revoke_key",
  "servers.rotate_key",
  "share_links.revoke",
  "storage.disconnect",
  "tokens.revoke",
];

/** An agent's to do, and why it gives nobody anything. */
const AN_AGENTS_TOO: Record<string, string> = {
  "alerts.settings.update": "which alerts are mailed; where to is marked",
  "billing.checkout": "opens Stripe's page, where a person pays",
  "billing.portal": "opens Stripe's page, where a person signs in",
  "clouds.limit": "a number in the team's own account, changed back the same way",
  "clouds.scaling": "how the autoscaler treats the team's own account, changed back the same way",
  "clouds.size": "the size of the servers made next in the team's own account",
  "clouds.sizes_for_token": "reads a list",
  "deployments.create": "what an agent is for: a branch of the project's own repository",
  "domains.add": "answers nowhere until the domain's owner points it here",
  "edge.enable": "an address of the team's own, given back the same way",
  "env.set": "what an agent is for; it is never told a value",
  "import.vercel": "a project of its own, made with a token a person gave",
  "networks.create": "a network with no project in it; adding one is marked",
  "projects.create": "a project of its own, which has no other's variables",
  "projects.update": "the project's own settings, each changed back the same way",
  "referrals.copied": "counts a copy",
  "servers.create": "in the team's own account, up to the limit a person set",
  "servers.install": "on a server a person connected",
  "servers.label": "what a server of the team's takes, changed back the same way",
  "servers.undrain": "a server of the team's takes apps again",
};

const here = new URL("./", import.meta.url);
const sources = readdirSync(here)
  // The activity log's words name every operation and send none.
  .filter((file) => /\.tsx?$/.test(file) && !file.endsWith(".test.ts") && file !== "activity-words.ts")
  .map((file) => ({ file, text: readFileSync(new URL(file, here), "utf8") }));

/** The operations that change something, each with the files that send it. */
const sent = new Map<string, string[]>();
for (const { id, method } of Object.values(OPERATIONS)) {
  if (method === "GET") continue;
  const files = sources.filter(({ text }) => text.includes(`"${id}"`)).map(({ file }) => file);
  if (files.length > 0) sent.set(id, files);
}

const marksIn = (file: string) =>
  sources.find((s) => s.file === file)?.text.match(/ data-agent-confirm=/g)?.length ?? 0;

test("every change the dashboard can make is a person's or an agent's too, said once", () => {
  const said = [...GIVES_ACCESS, ...TAKES_AWAY, ...Object.keys(AN_AGENTS_TOO)];
  assert.deepEqual(said.sort(), [...sent.keys()].sort());
});

test("a button that gives access says what it gives, and leaves it to a person", () => {
  for (const { file } of sources) {
    const gives = GIVES_ACCESS.filter((id) => sent.get(id)?.includes(file));
    // `Confirm` marks its own button, so the marks counted are the ones written beside a button that gives.
    assert.ok(marksIn(file) >= gives.length, `${file} sends ${gives.join(", ")}: ${marksIn(file)} marked`);
  }
});

test("a button that takes something away is marked, or asks for its name to be typed", () => {
  for (const id of TAKES_AWAY) {
    for (const file of sent.get(id) ?? []) {
      const text = sources.find((s) => s.file === file)?.text ?? "";
      assert.ok(marksIn(file) > 0 || text.includes("<Confirm"), `${file} sends ${id} with no mark`);
    }
  }
});

test("a secret shown once is out of an agent's sight", () => {
  for (const id of ["tokens.create", "bypass.create", "share.create", "env.export", "servers.install_script"]) {
    const from = sources.filter(({ text }) => text.includes(`"${id}"`));
    assert.ok(from.length > 0, `nothing sends ${id}`);
    for (const { file, text } of from) {
      // `Command`'s `secret` puts the mark on what it shows.
      const hidden = /<Command\s(?:[^>]*\s)?secret\s/.test(text) || text.includes(" data-agent-hidden");
      assert.ok(hidden, `${file} shows what ${id} answers`);
    }
  }
});
