// What every area of the walk shares: the stack, the transcript, sending requests and commands (each in a file of its
// own, all handed on here), and projects: their repositories, deploys and addresses.
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { E } from "./stack.mjs";
import { Failed, notHere, quietly } from "./transcript.mjs";
import { api, RanOut, run, until, visit, weft } from "./send.mjs";

export * from "./stack.mjs";
export * from "./normalise.mjs";
export * from "./transcript.mjs";
export * from "./send.mjs";

// ---- projects ----------------------------------------------------------------------------------------------------
const deployments = async (project, options) => {
  const answer = await quietly(() => api("GET", `/v1/projects/${project}/deployments`, options));
  if (answer.status !== 200) throw new Failed(`${project}'s deployments: ${answer.status} ${answer.text.slice(0, 200)}`);
  return answer.json();
};
export { deployments };
/** srv_a, the operator's own server, by its whole id: one made up for another server may begin with the same letters. */
export const SRV_A = /\bsrv_a\b/;
/** The last lines of `text` that say something, on one line: a step's failure is one line of the job's log. */
const lastOf = (text, lines = 5) => text.split("\n").filter((line) => line.trim()).slice(-lines).map((line) => line.trim().slice(0, 300)).join(" | ") || "nothing";
/** What became of the newest deployment of `project` (or `id`), for a wait that ran out: none, or how it stands and what its build last printed. */
async function became(project, { id, ...options }) {
  const soon = { ...options, timeout: 10_000 };
  const list = await deployments(project, soon);
  const one = id ? list.find((d) => d.id === id) : list[0];
  if (!one) return `${project} has no deployment${id ? ` ${id}` : ""}`;
  const said = await quietly(() => api("GET", `/v1/projects/${project}/deployments/${one.id}/logs`, soon));
  const output = said.status === 200 ? lastOf(said.json().lines.map((line) => line.text).join("\n")) : `${said.status} ${said.text.slice(0, 200)}`;
  return `${one.id} is ${one.status}${one.going_live ? " and still to go live" : ""}, its error: ${one.error ?? "none"}, its build's output ends: ${output}`;
}
/**
 * Waits for the newest deployment of `project` (or `id`) to be built, and live where it goes live by itself, and answers
 * it. Where the wait runs out, the failure says what became of it, and the last lines of `logs`: what each is, and what
 * reads it.
 */
export async function built(project, { logs = {}, ...options } = {}) {
  try {
    return await ended(project, options);
  } catch (error) {
    if (!(error instanceof RanOut)) throw error;
    const parts = [error.message, await became(project, options).catch((why) => `what became of it is not known: ${why.message}`)];
    for (const [what, read] of Object.entries(logs)) {
      try {
        parts.push(`${what} ends: ${lastOf(read())}`);
      } catch (why) {
        parts.push(`${what} cannot be read: ${why.message}`);
      }
    }
    // On one line, since a step writes down only the first few of its failure.
    throw new Failed(parts.join("; ").replace(/\s*\n\s*/g, " | "));
  }
}
/** How long a deployment gets to end. A step that waits for one gets longer, or its limit ends the wait before the deployment has had its time. */
export const DEPLOY_ENDS = 140_000;
async function ended(project, { id, status = "ready", timeout = DEPLOY_ENDS, ...options }) {
  const found = await until(
    `${project}'s deployment to end`,
    async () => {
      const list = await deployments(project, options);
      const one = id ? list.find((d) => d.id === id) : list[0];
      // Ready is written down before production moves to it, and until then its `url` is its branch's preview (specs/tla/GoingLive.tla).
      return one && !one.going_live && ["ready", "failed", "superseded", "skipped", "canceled"].includes(one.status) ? one : false;
    },
    { timeout },
  );
  // What it runs is written down a moment after it is ready.
  if (found.status === "ready") await until(`${project} to say what it runs`, async () => (found.running = (await deployments(project, options)).find((d) => d.id === found.id)?.running), { timeout: 20_000 });
  // A pull tried again and again ends as a build past its time, and why is in its output alone.
  const why = async () => `${found.error} ${(await quietly(() => api("GET", `/v1/projects/${project}/deployments/${found.id}/logs`, options))).text}`;
  if (found.status === "failed" && status !== "failed" && /toomanyrequests/.test(await why())) notHere("Docker Hub takes no more pulls from this address for now, so the image cannot be built");
  if (status && found.status !== status) throw new Failed(`${project}'s deployment is ${found.status}, not ${status}: ${JSON.stringify(found).slice(0, 700)}`);
  return found;
}
/** Waits until its server has said that it serves the production of `project` (or `id`), which it does some seconds after
 * it does: a list calls it ready until then, not running, and what a promote or a rollback answers is by what it last said. */
export const heard = (project, { id, ...options } = {}) => until(`the server of ${project} to say what it serves`, async () => (await deployments(project, options)).find((d) => (id ? d.id === id : d.production))?.app, { timeout: 60_000 });
/** `weft deploy` and what it became. */
export async function deploy(project, args = [], options = {}) {
  const { status, token, as, ...rest } = options;
  const ran = await weft(["--json", "deploy", project, ...args], { code: 0, token, as, ...rest });
  const { id } = ran.json().deployment ?? ran.json();
  return built(project, { id, status, token });
}
/**
 * `weft deploy` of `folder` as it is on this machine, and what it became, whatever that is. A deploy that ends other than 0
 * fails at once with what it said: it may have made no deployment, and there is nothing to wait for.
 */
export async function deployFolder(project, folder, { token, as, api: base, ...options } = {}) {
  const ran = await weft(["deploy", project, "--folder", "."], { cwd: folder, code: 0, token, as, api: base });
  await built(project, { token, base, status: null, ...options });
  return ran;
}
/** Waits until a visitor to `host` is answered as `held` wants. */
export async function serves(host, at, held, options = {}) {
  const { timeout = 45_000, ...rest } = options;
  await until(`${host}${at} to answer as wanted`, async () => held(await visit(host, at, rest)), { timeout, every: 300 });
  return visit(host, at, rest);
}
export const hostOf = (url) => new URL(url).host;
/** Where a project's production answers: `<project>-<scope>.weft.localhost`, the scope made for each. */
export async function address(project, { token, as } = {}) {
  const got = (await quietly(() => weft(["--json", "projects", "get", project], { code: 0, token, as }))).json();
  return hostOf(got.url);
}
/** Makes a repository `acme/<name>` with these files (`{ link: "to" }` for a link), as a bare one the agent clones; answers its working folder. */
export async function repo(name, files, { branch = "main", message = "v1" } = {}) {
  const [work, bare, was] = [`${E}/work/${name}`, `${E}/git/acme/${name}.git`, `${E}/work/${name}.was`];
  for (const at of [work, was]) fs.rmSync(at, { recursive: true, force: true });
  if (fs.existsSync(bare)) fs.renameSync(bare, was);
  fs.mkdirSync(work, { recursive: true });
  await git(work, "init", "-q", "-b", branch);
  put(work, files);
  await commit(work, message);
  await git(work, "clone", "-q", "--bare", work, bare);
  // As GitHub has it: a commit that no branch leads to any more is still there for who names it.
  await git(bare, "config", "uploadpack.allowAnySHA1InWant", "true");
  if (fs.existsSync(was)) await git(bare, "fetch", "-q", was, "+refs/*:refs/was/*");
  return work;
}
/** `folder`, which a step before this one made: with none, that step failed, and what follows is not for the checkout. */
function made(folder) {
  if (!path.isAbsolute(folder ?? "")) throw new Failed("no folder to work in: the step that was to make it failed");
  return folder;
}
export function put(folder, files) {
  made(folder);
  for (const [name, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(`${folder}/${name}`), { recursive: true });
    if (typeof text.link === "string") {
      fs.rmSync(`${folder}/${name}`, { recursive: true, force: true });
      fs.symlinkSync(text.link, `${folder}/${name}`);
      continue;
    }
    fs.writeFileSync(`${folder}/${name}`, typeof text === "string" || Buffer.isBuffer(text) ? text : JSON.stringify(text, null, 2));
  }
}
export async function git(cwd, ...args) {
  const ran = await quietly(() => run("git", args, { cwd: made(cwd), env: { GIT_CONFIG_GLOBAL: "/dev/null", GIT_TERMINAL_PROMPT: "0" } }));
  if (ran.code !== 0) throw new Failed(`git ${args.join(" ")}: ${ran.all}`);
  return ran.out.trim();
}
export async function commit(work, message) {
  await git(work, "add", "-A");
  // One date for every commit, so a run's commits are the last run's.
  const env = { GIT_AUTHOR_DATE: "2026-01-02T03:04:05Z", GIT_COMMITTER_DATE: "2026-01-02T03:04:05Z", GIT_CONFIG_GLOBAL: "/dev/null" };
  await quietly(() => run("git", ["-c", "user.name=Ada Lovelace", "-c", "user.email=ada@example.com", "commit", "-qm", message, "--allow-empty"], { cwd: work, env }));
  return git(work, "rev-parse", "HEAD");
}
/** Pushes `branch` of a working folder to its bare repository. */
export const push = (work, name, branch = "main") => git(work, "push", "-q", "-f", `${E}/git/acme/${name}.git`, branch);
/** A GitHub delivery, signed with the stack's webhook secret unless `secret` says otherwise. */
export function deliver(event, payload, { id = crypto.randomUUID(), secret = fs.readFileSync(`${E}/webhook-secret`, "utf8").trim(), base } = {}) {
  const body = JSON.stringify(payload);
  const signature = `sha256=${crypto.createHmac("sha256", secret).update(body).digest("hex")}`;
  return api("POST", "/v1/webhooks/github", {
    token: null,
    who: "GitHub",
    base,
    body,
    headers: { "x-github-event": event, "x-github-delivery": id, "x-hub-signature-256": signature },
  });
}
