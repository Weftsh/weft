// Where a project stands, in the words and colour its row on the projects page shows: is it up, and is anything
// under way or broken since. The colour is never alone: `says` carries the same state in words.

import type { Deployment, Project } from "@weft/sdk";
import type { Tone } from "@weft/ui";

import { ago } from "./when.ts";

export interface Standing {
  /** The dot's colour: live, a build under way, one that waits for a server, the last build broken, or nothing
   * served yet. */
  readonly tone: Extract<Tone, "good" | "busy" | "bad" | "neutral"> | "waits";
  /** The state in words: "Live", "Building", "Failed", "Not deployed yet", "Taken down". */
  readonly state: string;
  /** What production serves, or what happened instead: "main@1a2b3c4 · 2 hours ago". */
  readonly detail: string;
  /** Something after production worth a look: a build under way or one that failed, on another branch. */
  readonly since?: { readonly tone: "busy" | "bad"; readonly text: string };
}

/** `branch@commit`, or the branch alone when the deploy named no commit. */
export function source(deployment: Pick<Deployment, "branch" | "commit">): string {
  return deployment.commit ? `${deployment.branch}@${deployment.commit.slice(0, 7)}` : deployment.branch;
}

function since(newest: Deployment | undefined): Standing["since"] {
  if (newest?.status === "building" && newest.waits)
    return { tone: "busy", text: `${newest.branch} waits for a server` };
  if (newest?.status === "building") return { tone: "busy", text: `Building ${newest.branch}` };
  if (newest?.status === "failed") return { tone: "bad", text: `${newest.branch} failed` };
  return undefined;
}

export function standingOf(project: Project, now = Date.now()): Standing {
  const { production, newest, taken_down } = project;
  // Nothing serves it, whatever production was (decision 0089): the reason is what its team needs.
  if (taken_down) return { tone: "bad", state: "Taken down", detail: taken_down.reason };
  if (production) {
    return {
      tone: "good",
      state: "Live",
      detail: `${source(production)} · ${ago(production.created_at, now)}`,
      since: since(newest),
    };
  }
  if (newest?.status === "building" && newest.waits) {
    return { tone: "waits", state: "Waiting for a server", detail: newest.waits };
  }
  if (newest?.status === "building") {
    return { tone: "busy", state: "Building", detail: `${source(newest)}, its first deploy` };
  }
  if (newest?.status === "failed") {
    return { tone: "bad", state: "Failed", detail: `${source(newest)} · ${ago(newest.created_at, now)}` };
  }
  if (newest?.status === "skipped") {
    return { tone: "neutral", state: "Not in production yet", detail: `${source(newest)} was skipped` };
  }
  if (newest) {
    return { tone: "neutral", state: "Not in production yet", detail: `a preview of ${newest.branch} is ready` };
  }
  return { tone: "neutral", state: "Not deployed yet", detail: project.repo };
}
