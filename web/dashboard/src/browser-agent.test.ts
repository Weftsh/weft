// What an AI agent in the browser may do on the dashboard (decision 0042). It reads what anyone can write on the page, a
// commit's message or a line of an app's log, so giving access, choosing the code that runs, spending the team's money,
// removing something and changing production are a person's: the button carries `data-agent-confirm`, and `allowStep` in
// `@weft/ui` refuses the step. What an operation does is the contract's to say (`does`, from `Operation::effect`): a
// button that sends one that does more than read is a person's, unless it is named here with why an agent may press it,
// so a new one is marked or decided as it is written.

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

import { OPERATIONS } from "@weft/sdk";

/** What an agent may send itself, and why: an operation, or one of the files that send it. */
const AN_AGENTS_TOO: Record<string, string> = {
  "alerts.settings.update": "which alerts are mailed, to addresses a person let in",
  "auto-deploy.tsx projects.update": "whether pushes deploy, which one more press takes back; it names no code",
  "billing.checkout": "opens Stripe's page, where a person pays",
  "branch-previews.tsx projects.update": "whether branches get previews, which one more press takes back",
  "env.set": "what an agent is for, production's too: it sets a value and is never told one (agents.feature)",
  "freeze.tsx projects.update": "when an idle app freezes; it wakes on its next request",
  "marketplace.backup": "one more backup, in the bucket a person chose",
  "networks.create": "a network with no project in it; putting one in is a person's",
  "referrals.copied": "counts a copy",
  "servers.label": "which of the team's own apps a server of its own takes next",
  "servers.undrain": "a server of the team's own takes its apps again",
  "uptime-alerts.tsx projects.update": "when the team is told that production is down",
  "worker-only.tsx projects.update": "whether the app answers requests, which one more press takes back",
};

/** One button that sends one of two, or two in one press: a mark between them. */
const TWO_ON_A_BUTTON: Record<string, string> = {
  "deployments.tsx": "promotes a deployment, or rolls back to the one before",
  "new-project.tsx": "makes the project, then deploys it",
};

/** The pages of the control plane a form here goes to, by the address it is sent to, that an agent may send one to. */
const PAGES_AN_AGENT_OPENS: Record<string, string> = {
  SIGN_OUT_URL: "signs this browser out, and the person signs in again",
};

const here = new URL("./", import.meta.url);
const sources = readdirSync(here)
  // The activity log's words name every operation and send none.
  .filter((file) => /\.tsx?$/.test(file) && !file.endsWith(".test.ts") && file !== "activity-words.ts")
  .map((file) => ({ file, text: readFileSync(new URL(file, here), "utf8") }));

const count = (text: string, what: RegExp) => text.match(what)?.length ?? 0;

/** The ways a file sends `id`: each call that names it, or one where the name is worked out. */
const sends = (text: string, id: string) =>
  text.includes(`"${id}"`) ? Math.max(1, count(text, new RegExp(`call\\("${id}"`, "g"))) : 0;

/** What a person is asked before: whatever does more than read, or make a link for the page itself to read by. */
const changing = Object.values(OPERATIONS)
  .filter(({ does }) => does !== "reads" && does !== "links")
  .map(({ id }) => id);

test("a button that changes something is left to a person, or named with why an agent may press it", () => {
  const used = new Set<string>();
  const unmarked = [];
  for (const { file, text } of sources) {
    const persons = changing.filter((id) => {
      if (sends(text, id) === 0) return false;
      const reason = [id, `${file} ${id}`].find((name) => name in AN_AGENTS_TOO);
      if (reason) used.add(reason);
      return !reason;
    });
    const needed = persons.reduce((sum, id) => sum + sends(text, id), 0) - (file in TWO_ON_A_BUTTON ? 1 : 0);
    // `Confirm`, which asks for a name to be typed, and `SettingField` mark the button they draw.
    const marked = count(text, / data-agent-confirm=|<Confirm\s|<SettingField\s/g);
    if (marked < needed) unmarked.push(`${file} sends ${persons.join(", ")}, with ${marked} of ${needed} marked`);
  }
  assert.deepEqual(unmarked, []);
  assert.deepEqual([...used].sort(), Object.keys(AN_AGENTS_TOO).sort(), "each one named is sent");
});

test("a form that goes to a page of the control plane is left to a person, or named with why an agent may send it", () => {
  const sent = new Set<string>();
  for (const { file, text } of sources) {
    for (const [form, to = ""] of text.matchAll(/<form\s[^>]*action=\{(\w+)\}[^]*?<\/form>/g)) {
      sent.add(to);
      if (to in PAGES_AN_AGENT_OPENS) continue;
      // The operations no session may ask for go this way, and `OPERATIONS` says nothing of a page.
      assert.match(form, /<Button\s[^>]*type="submit"[^>]*\sdata-agent-confirm=/, `${file} sends a form to ${to}`);
    }
  }
  assert.deepEqual([...sent].sort(), ["ADD_MEMBER_URL", ...Object.keys(PAGES_AN_AGENT_OPENS)].sort());
});

test("a secret shown once is out of an agent's sight", () => {
  for (const id of ["bypass.create", "share.create", "env.export", "webhooks.create", "webhooks.rotate"]) {
    const from = sources.filter(({ text }) => text.includes(`"${id}"`));
    assert.ok(from.length > 0, `nothing sends ${id}`);
    for (const { file, text } of from) {
      // `Command`'s `secret` puts the mark on what it shows.
      const hidden = /<Command\s(?:[^>]*\s)?secret\s/.test(text) || text.includes(" data-agent-hidden");
      assert.ok(hidden, `${file} shows what ${id} answers`);
    }
  }
});
