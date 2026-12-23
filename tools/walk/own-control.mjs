// A control plane of an area's own, its data in memory, beside the stack's: for settings the stack's cannot have too.
import crypto from "node:crypto";
import fs from "node:fs";
import { spawn } from "node:child_process";
import { ask, check, E, quietly, run, TREE, until, weft } from "./lib.mjs";

export const PROGRAM = `${TREE}/target/debug/weft-control-plane`;
/** Only what each program is given: none of the stack's own settings. */
export const clean = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^WEFT_(?!E2E)/.test(k)));
const started = [];
process.on("exit", () => started.forEach((child) => child.kill()));
/** A program that goes when the area does, or when the walk is stopped. */
export function beside(name, command, args, env = {}) {
  const out = fs.openSync(`${E}/walk/${name}.log`, "w");
  const child = spawn(command, args, { cwd: E, env: { ...clean, ...env }, stdio: ["ignore", out, out] });
  fs.writeFileSync(`${E}/walk/pids/${name}`, String(child.pid));
  started.push(child);
  return child;
}
/** A database of its own on the stack's Postgres, empty: where it is, what asks it, and what takes it away. */
export async function database(name) {
  const at = (which) => `postgres://weft@127.0.0.1:55432/${which}`;
  const psql = async (words, which = name) => {
    const ran = await quietly(() => run("psql", ["-qAt", at(which), "-c", words]));
    check(ran.code === 0, `psql: ${ran.all.slice(0, 200)}`);
    return ran.out.trim();
  };
  const gone = () => psql(`DROP DATABASE IF EXISTS ${name} WITH (FORCE)`, "postgres");
  await gone();
  await psql(`CREATE DATABASE ${name}`, "postgres");
  return { url: at(name), psql, gone };
}
/** Where one would listen on `port`, its operator's token, what it is started with, and its operator's commands. */
export function ownControl(port) {
  const at = `http://127.0.0.1:${port}`;
  const token = crypto.randomBytes(32).toString("hex");
  const settings = {
    WEFT_TOKEN: token, WEFT_LISTEN: `127.0.0.1:${port}`, WEFT_PUBLIC_URL: at, WEFT_SECRET_KEY: crypto.randomBytes(32).toString("hex"),
    WEFT_GITHUB_URL: "http://127.0.0.1:4701", WEFT_GITHUB_API_URL: "http://127.0.0.1:4701", WEFT_GITHUB_CLIENT_ID: "stand-in", WEFT_GITHUB_CLIENT_SECRET: "stand-in",
    WEFT_HETZNER_API_URL: "http://127.0.0.1:4702", WEFT_DIGITALOCEAN_API_URL: "http://127.0.0.1:4702", WEFT_VULTR_API_URL: "http://127.0.0.1:4702", WEFT_VERCEL_API_URL: "http://127.0.0.1:4703",
  };
  /** Starts it with `env` beside those; answers what stops it. `program`: another build's control plane. */
  const start = async (name, env, program = PROGRAM) => {
    const child = beside(`cp-${name}`, program, [], { ...settings, ...env });
    await until(`the ${name} control plane to answer`, async () => (await ask(`${at}/healthz`)).status === 200, { timeout: 20_000, every: 100 });
    return async (signal = "SIGTERM") => {
      child.kill(signal);
      await until("it to stop", async () => child.exitCode !== null || child.signalCode !== null, { timeout: 20_000, every: 100 });
    };
  };
  return { at, token, settings, start, op: (args, options = {}) => weft(args, { token, api: at, ...options }) };
}
