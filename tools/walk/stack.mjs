// Where the stack under test is, and small things every part of the walk uses.
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";

export const E = process.env.WEFT_E2E ?? "/tmp/weft-e2e";
export const HERE = path.dirname(new URL(import.meta.url).pathname);
export const TREE = process.env.WALK_TREE ?? path.resolve(HERE, "../..");
export const OUT = process.env.WALK_OUT;
export const CP = "http://127.0.0.1:4700";
/** Where the names Weft gives its apps are. */
export const ZONE = "weft.localhost";
export const W = `${TREE}/target/debug/weft`;
export const SCRATCH = `${E}/walk`;
export const operator = () => fs.readFileSync(`${E}/token`, "utf8").trim();
/** How many times longer than on a quiet machine to wait before saying something did not happen (WALK_PATIENCE). */
export const PATIENCE = Number(process.env.WALK_PATIENCE ?? 2);
export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
export const sha256 = (text) => crypto.createHash("sha256").update(text).digest("hex");
/** Why no preview has a screenshot here, for a step's `known`: nothing where systemd does not run, the agents' sandbox, whose own Chrome draws. */
export const UNDRAWN = fs.existsSync("/run/systemd/system") ? "#724: the agent's Chrome never draws here, and each preview's screenshot holds up the next for a minute" : undefined;
/** Playwright: the dashboard's own, or the machine's. */
export function playwright() {
  try {
    return createRequire(`${TREE}/web/dashboard/package.json`)("@playwright/test");
  } catch {
    return createRequire(import.meta.url)("playwright");
  }
}
