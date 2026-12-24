// Pure mapping for the Live Run Timeline card: mirrors weft-domain `run_timeline` and the wire
// `TimelineView` (decision 0224). Parses `weft:progress` log lines; never invents percentage bars.

import type { Timeline } from "@weft/sdk";

/** Wire `TimelineView` from the SDK. */
export type ApiTimeline = Timeline;

export type StepState = "pending" | "active" | "complete" | "failed";
export type RunState = "running" | "ready" | "failed";

export interface TimelineStepView {
  readonly id: string;
  readonly name: string;
  readonly state: StepState;
  /** Live sub-status while active. */
  readonly subStatus?: string;
  /** ↻ N after a self-heal; 0 omitted in the UI. */
  readonly retryCount: number;
  readonly retry?: { readonly reason: string; readonly attempt: number };
}

export interface RunTimelineView {
  readonly kind: "deploy" | "provision";
  readonly title: string;
  readonly state: RunState;
  readonly startedAt: number;
  readonly finishedAt?: number;
  readonly steps: readonly TimelineStepView[];
  readonly chips: readonly string[];
  /** 1-based for "Step X of Y". */
  readonly stepOf: number;
  readonly stepTotal: number;
}

export const DEPLOY_STEPS = [
  { id: "clone", name: "Clone" },
  { id: "build", name: "Build" },
  { id: "health", name: "Health check" },
  { id: "cutover", name: "Cutover" },
] as const;

export const PROVISION_STEPS = [
  { id: "create", name: "Create server" },
  { id: "install", name: "Install runtime" },
  { id: "edge", name: "Connect edge" },
  { id: "ready", name: "Ready" },
] as const;

/** A progress event from a `weft:progress` line (domain `ProgressEvent`). */
export interface ProgressEvent {
  readonly step: string;
  readonly subStatus?: string;
  readonly retry?: { readonly reason: string; readonly attempt: number };
  readonly done: boolean;
  readonly at: number;
}

/** `14s`, `1m 05s`, `2h 03m` — freeze by passing a finished end. */
export function elapsedWords(startedMs: number, endMs: number): string {
  const secs = Math.max(0, Math.floor((endMs - startedMs) / 1000));
  if (secs < 60) return `${secs}s`;
  if (secs < 3600) {
    const minutes = Math.floor(secs / 60);
    const rem = secs % 60;
    return `${minutes}m ${String(rem).padStart(2, "0")}s`;
  }
  const hours = Math.floor(secs / 3600);
  const minutes = Math.floor((secs % 3600) / 60);
  return `${hours}h ${String(minutes).padStart(2, "0")}m`;
}

/**
 * What the card shows for elapsed time. Terminal runs freeze at `finishedAt`; without a completion
 * timestamp they omit the timer rather than counting up from `startedAt` forever. Running runs use `now`.
 */
export function displayElapsed(
  startedAt: number,
  finishedAt: number | undefined,
  running: boolean,
  now: number,
): string | undefined {
  if (!running && finishedAt === undefined) return undefined;
  return elapsedWords(startedAt, finishedAt ?? now);
}

/** Drop `production` / `preview` — the deployment row header already shows that. */
export function withoutEnvChips(chips: readonly string[]): string[] {
  return chips.filter((chip) => {
    const lower = chip.trim().toLowerCase();
    return lower !== "production" && lower !== "preview";
  });
}

/** What a line the agent writes for this timeline starts with. */
const PROGRESS = "weft:progress";

/**
 * A log's lines without those Weft writes to itself, for a view a person reads. The timeline reads the same lines whole.
 */
export function withoutProgress<L extends { readonly text: string }>(lines: readonly L[]): readonly L[] {
  return lines.filter((line) => !line.text.startsWith(PROGRESS));
}

/**
 * The longest `weft:progress` line read, in characters. The agent writes about a hundred; a build's own commands print
 * into the same log, 4096 characters a line and 2000 lines of it kept, and the page reads every one again as more
 * arrive.
 */
export const MAX_PROGRESS_LINE = 512;

/**
 * Parse `weft:progress` fields: values may hold spaces until the next `key=`. Every character is read through `at`,
 * and a few times at most however the text is made: a test counts them, as `fields` in the domain's `run_timeline`
 * is held to.
 */
export function fields(
  rest: string,
  at: (index: number) => string | undefined = (index) => rest[index],
): readonly [string, string][] {
  const isSpace = (index: number): boolean => {
    const char = at(index);
    return char === " " || (char !== undefined && /\s/.test(char));
  };
  const skipSpaces = (from: number): number => {
    let index = from;
    while (isSpace(index)) index += 1;
    return index;
  };
  const out: [string, string][] = [];
  let i = skipSpaces(0);
  while (i < rest.length) {
    const keyStart = i;
    while (i < rest.length && at(i) !== "=" && !isSpace(i)) i += 1;
    const key = rest.slice(keyStart, i);
    if (at(i) !== "=") {
      out.push([key, ""]);
      i = skipSpaces(i);
      continue;
    }
    i += 1;
    const valueStart = i;
    while (i < rest.length) {
      if (!isSpace(i)) {
        i += 1;
        continue;
      }
      const after = skipSpaces(i + 1);
      if (nextField(at, after)) break;
      // Past the whole run of spaces: read again from each one of it, a line of spaces took n² reads.
      i = after;
    }
    out.push([key, rest.slice(valueStart, i).trimEnd()]);
    i = skipSpaces(i);
  }
  return out;
}

/** Whether another field starts at `start`: `key=…`, or a bare flag (`done`). */
function nextField(at: (index: number) => string | undefined, start: number): boolean {
  if (!/^[a-zA-Z]$/.test(at(start) ?? "")) return false;
  let word = "";
  let i = start;
  for (let char = at(i); char !== undefined && /[a-zA-Z0-9_]/.test(char); char = at(i)) {
    word += char;
    i += 1;
  }
  return at(i) === "=" || word === "done";
}

/** Parse one log line for a progress marker; one longer than the agent writes is none. */
export function parseProgressLine(text: string, at = 0): ProgressEvent | undefined {
  if (text.length > MAX_PROGRESS_LINE) return undefined;
  const trimmed = text.trim();
  if (!trimmed.startsWith(PROGRESS)) return undefined;
  const rest = trimmed.slice(PROGRESS.length).trimStart();
  if (!rest) return undefined;
  let step: string | undefined;
  let subStatus: string | undefined;
  let reason: string | undefined;
  let retryAttempt: number | undefined;
  let done = false;
  for (const [key, value] of fields(rest)) {
    if (key === "step" && value) step = value;
    else if (key === "sub" && value) subStatus = value;
    else if (key === "reason" && value) reason = value;
    else if (key === "retry") {
      const n = Number(value);
      if (Number.isFinite(n) && n >= 1) retryAttempt = n;
    } else if (key === "done") {
      done = value === "" || value === "1" || value.toLowerCase() === "true";
    }
  }
  if (!step) return undefined;
  let retry: ProgressEvent["retry"];
  if (reason !== undefined || retryAttempt !== undefined) {
    retry = { reason: reason ?? "", attempt: retryAttempt ?? 1 };
  }
  return { step, ...(subStatus ? { subStatus } : {}), ...(retry ? { retry } : {}), done, at };
}

/** Events from log lines that carry `weft:progress`. */
export function eventsFromLogs(lines: readonly { readonly at: number; readonly text: string }[]): ProgressEvent[] {
  return lines.flatMap((line) => {
    const event = parseProgressLine(line.text, line.at);
    return event ? [event] : [];
  });
}

function blank(kind: "deploy" | "provision", connected: boolean): TimelineStepView[] {
  const table = kind === "deploy" ? DEPLOY_STEPS : PROVISION_STEPS.filter((step) => !connected || step.id !== "create");
  return table.map((s) => ({ id: s.id, name: s.name, state: "pending" as StepState, retryCount: 0 }));
}

function activate(
  steps: TimelineStepView[],
  index: number,
  subStatus: string | undefined,
  retry: TimelineStepView["retry"],
): void {
  for (let i = 0; i < steps.length; i += 1) {
    const step = steps[i]!;
    if (i < index && step.state !== "failed") {
      steps[i] = { ...step, state: "complete", subStatus: undefined, retry: undefined };
    } else if (i === index) {
      const retryCount = retry ? Math.max(step.retryCount, retry.attempt) : step.retryCount;
      steps[i] = {
        ...step,
        state: "active",
        subStatus,
        retryCount,
        retry: retry ?? undefined,
      };
    } else if (step.state === "active") {
      steps[i] = { ...step, state: "pending", subStatus: undefined, retry: undefined };
    }
  }
}

function applyEvent(steps: TimelineStepView[], event: ProgressEvent): number {
  const index = steps.findIndex((s) => s.id === event.step);
  if (index < 0) return 0;
  for (let i = 0; i < index; i += 1) {
    const step = steps[i]!;
    if (step.state !== "failed") {
      steps[i] = { ...step, state: "complete", subStatus: undefined, retry: undefined };
    }
  }
  if (event.done) {
    const step = steps[index]!;
    steps[index] = { ...step, state: "complete", subStatus: undefined, retry: undefined };
    return index;
  }
  activate(steps, index, event.subStatus, event.retry);
  return index;
}

interface BuildArgs {
  readonly kind: "deploy" | "provision";
  /** A server a person connected: Weft did not create it, so no step says so. */
  readonly connected?: boolean;
  readonly title: string;
  readonly chips: readonly string[];
  readonly startedAt: number;
  readonly finishedAt?: number;
  /** `undefined` while running; ok / failed when terminal. */
  readonly terminal?: "ready" | "failed";
  readonly events?: readonly ProgressEvent[];
  readonly waiting?: string;
  /** Prefer this when present and there are no finer log events. */
  readonly api?: ApiTimeline;
}

function fromApi(api: ApiTimeline, runState: RunState): RunTimelineView {
  const kind = api.kind === "provision" ? "provision" : "deploy";
  const steps: TimelineStepView[] = api.steps.map((s) => ({
    id: s.id,
    name: s.name,
    state: (["pending", "active", "complete", "failed"].includes(s.state) ? s.state : "pending") as StepState,
    subStatus: s.sub_status,
    retryCount: s.retry_count ?? 0,
    retry: s.retry,
  }));
  return {
    kind,
    title: api.title,
    state: runState,
    startedAt: api.started_at,
    // Prefer the API's finished_at; never invent Date.now() for terminal runs here.
    finishedAt: api.finished_at,
    steps,
    chips: withoutEnvChips(api.chips ?? []),
    stepOf: Math.min(api.current_index, steps.length - 1) + 1,
    stepTotal: steps.length,
  };
}

/** Build the view a card renders. Prefers API `timeline` when no log events refine it. */
export function buildTimeline(args: BuildArgs): RunTimelineView {
  const runState: RunState = args.terminal === "failed" ? "failed" : args.terminal === "ready" ? "ready" : "running";
  const events = args.events ?? [];
  if (args.api && events.length === 0) {
    return fromApi(args.api, runState);
  }

  const steps = blank(args.kind, args.connected ?? false);
  if (events.length === 0) {
    if (args.waiting) activate(steps, 0, args.waiting, undefined);
    else if (!args.terminal) activate(steps, 0, undefined, undefined);
  } else {
    for (const event of events) applyEvent(steps, event);
  }

  let currentIndex: number;
  if (args.terminal === "ready") {
    for (let i = 0; i < steps.length; i += 1) {
      const step = steps[i]!;
      steps[i] = { ...step, state: "complete", subStatus: undefined, retry: undefined };
    }
    currentIndex = steps.length - 1;
  } else if (args.terminal === "failed") {
    let failAt = [...steps]
      .map((s, i) => (s.state === "active" ? i : -1))
      .filter((i) => i >= 0)
      .at(-1);
    if (failAt === undefined) {
      failAt =
        [...steps]
          .map((s, i) => (s.state === "complete" ? i : -1))
          .filter((i) => i >= 0)
          .at(-1) ?? 0;
    }
    for (let i = 0; i < steps.length; i += 1) {
      const step = steps[i]!;
      if (i === failAt) steps[i] = { ...step, state: "failed", subStatus: step.subStatus, retry: undefined };
      else if (i > failAt) steps[i] = { ...step, state: "pending", subStatus: undefined, retry: undefined };
    }
    currentIndex = failAt;
  } else {
    currentIndex =
      [...steps]
        .map((s, i) => (s.state === "active" ? i : -1))
        .filter((i) => i >= 0)
        .at(-1) ??
      [...steps]
        .map((s, i) => (s.state !== "pending" ? i : -1))
        .filter((i) => i >= 0)
        .at(-1) ??
      0;
  }

  return {
    kind: args.kind,
    title: args.title,
    state: runState,
    startedAt: args.api?.started_at ?? args.startedAt,
    finishedAt: args.terminal ? (args.finishedAt ?? args.api?.finished_at) : args.finishedAt,
    steps,
    chips: withoutEnvChips(args.chips),
    stepOf: currentIndex + 1,
    stepTotal: steps.length,
  };
}

export function deployTitle(branch: string, commit?: string): string {
  return commit ? `${branch}@${commit.slice(0, 7)}` : branch;
}

export function provisionTerminal(status: string): "ready" | "failed" | undefined {
  const s = status.trim().toLowerCase();
  if (s === "online" || s === "active") return "ready";
  if (s === "offline" || s === "removed") return "failed";
  return undefined;
}

/** Coarse provision seeding when the API has not answered a timeline yet. */
export function seedProvision(
  status: string,
  hasAddress: boolean,
): {
  waiting?: string;
  completeThrough?: number;
  active?: number;
} {
  const s = status.trim().toLowerCase();
  if (s === "provisioning" && !hasAddress) return { waiting: "Waiting for the server", active: 0 };
  if (s === "provisioning" || s === "not installed") {
    return { waiting: "Installing the agent", completeThrough: 0, active: 1 };
  }
  return { active: 0 };
}
