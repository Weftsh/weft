"use client";

// One operation's answer, read when a page opens and again on `reload()`: what it answered, or why it refused.
// Answers are kept while the dashboard is open, so a page seen before draws its last answer at once and reads again
// behind it; a read already on its way (a page's preload, another component's) is shared, never sent twice
// (decision 0042, "Fast by construction"). They go, with all that shows, once any call's answer says that the session
// acts for another team, for none, or is over (`whose.ts`).

import { ApiError, call, DROPPED, type Inputs, type SessionOperationId, type Watch, watchCalls } from "@weft/sdk";
import type { Outputs } from "@weft/sdk";
import { useCallback, useEffect, useEffectEvent, useState } from "react";

import { report } from "../errors/client-errors.ts";
import { markNow } from "./mark.ts";
import { arrived, looked, type Tab } from "./whose.ts";
import { GIVE_UP_MS } from "./within.ts";

/** An answer, and when it came. */
export interface Answered<T> {
  readonly data: T;
  readonly at: number;
}

export interface Read<T> {
  readonly data?: T;
  readonly error?: ApiError;
  readonly loading: boolean;
  /** The last answer, which stays when a read after it fails, as `data` does not: for a page that says it is old. */
  readonly last?: Answered<T> | undefined;
  /** While a read is on its way: since when it is waited for, however many times it was asked for since. */
  readonly since?: number | undefined;
  readonly reload: () => void;
  /** Reads now, and once more `ms` after that is answered, sooner if the page's own wait is shorter: for a change whose
   * end is known only in a moment. A refusal puts neither off for good: each is asked again until it is answered. */
  readonly reloadAndAgainIn: (ms: number) => void;
}

/** Whether this refusal is a connection / gateway failure worth reporting after retries are spent. */
function isConnectionFailure(error: ApiError): boolean {
  return error.status === 0 || error.status === 502 || error.status === 503 || error.status === 504;
}

/** An `ApiError` for whatever a call threw: the API's refusal, or the network's failure in words. */
export function asApiError(error: unknown): ApiError {
  if (error instanceof ApiError) {
    // A dropped answer is no failure: whoever asked for it is gone from the page.
    if (error.code !== DROPPED && isConnectionFailure(error)) report(error);
    return error;
  }
  const unavailable = new ApiError(
    0,
    "unavailable",
    "the control plane did not answer: check your connection and try again",
  );
  report(unavailable);
  return unavailable;
}

/** A preload shares a read started this recently, so pointing at a link again and again reads once. */
const RECENT_MS = 1000;

interface Latest {
  readonly answer: Promise<unknown>;
  readonly at: number;
  /** When the oldest of the reads nothing has answered since was sent: this one's `at`, unless it replaced one. */
  readonly since: number;
  /** Cuts it short, for everyone who shares it. */
  readonly stop: AbortController;
  /** What cuts it short, once someone will not wait for it for good. */
  limit?: ReturnType<typeof setTimeout>;
  settled: boolean;
}

interface Kept {
  /** The last answer, if any came. */
  readonly answered?: Answered<unknown>;
  /** The newest read. */
  readonly latest?: Latest;
}

const kept = new Map<string, Kept>();

function keyOf(id: SessionOperationId, inputs: unknown): string {
  return `${id} ${JSON.stringify(inputs)}`;
}

let tab: Tab = { mark: markNow(), began: 0 };
/** How many questions were asked, of any operation. */
let asked = 0;
const frames = new Set<() => void>();

/** How many times this tab began afresh. What was drawn before the last time is of another team or sign-in. */
export function began(): number {
  return tab.began;
}

/** Runs `frame` each time the tab begins afresh; returns a function that stops it. */
export function onBeganAfresh(frame: () => void): () => void {
  frames.add(frame);
  return () => {
    frames.delete(frame);
  };
}

function become(now: Tab): void {
  const afresh = now.began !== tab.began;
  tab = now;
  if (!afresh) return;
  kept.clear();
  for (const frame of frames) frame();
}

/** Asks who is signed in, as an operation was refused for want of a session: that answer decides. One on its way may
 * have been given before the session ended, so it is asked `again` after it. */
function askWho(again = true): void {
  const onItsWay = waitedSince("auth.whoami", {}) !== undefined;
  read("auth.whoami", {}, "on-its-way").then(
    () => onItsWay && again && askWho(false),
    () => undefined,
  );
}

/** Every call's question, and what its answer makes of the tab, a button's as much as a page's read. */
const watch: Watch = (id) => {
  become(looked(tab, markNow()));
  asked += 1;
  const question = { id, at: asked, under: tab.mark, began: tab.began };
  return (answer) => {
    const { tab: now, takes } = arrived(tab, question, answer, markNow());
    become(now);
    if (takes && answer.status === 401 && id !== "auth.whoami") askWho();
    return takes;
  };
};
watchCalls(watch);

function keptWithTime<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id]): Answered<Outputs[Id]> | undefined {
  // Rule 4 in specs/README.md: what is kept is drawn under the mark it was kept under, and without one not at all.
  if (tab.mark === undefined || tab.mark !== markNow()) return undefined;
  return kept.get(keyOf(id, inputs))?.answered as Answered<Outputs[Id]> | undefined;
}

/** The answer kept for a read, if one came and this browser is still signed in as it was then. */
export function keptAnswer<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id]): Outputs[Id] | undefined {
  return keptWithTime(id, inputs)?.data;
}

/** Since when a read has been waited for: when the oldest one that nothing has answered since was sent. */
export function waitedSince<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id]): number | undefined {
  const latest = kept.get(keyOf(id, inputs))?.latest;
  return latest && !latest.settled ? latest.since : undefined;
}

/** How a read may share one already made: never, while it is on its way, or if it was started this recently. */
type Sharing = "never" | "on-its-way" | { readonly startedWithinMs: number };

function shares(latest: Latest | undefined, sharing: Sharing, now: number): latest is Latest {
  if (!latest || sharing === "never") return false;
  if (!latest.settled) return true;
  return sharing !== "on-its-way" && now - latest.at < sharing.startedWithinMs;
}

/** Gives a read up `ms` after it was sent, if it has not ended by then. */
function giveUpAfter(latest: Latest, ms: number, now: number): void {
  if (latest.settled) return;
  latest.limit ??= setTimeout(() => latest.stop.abort(), latest.at + ms - now);
}

/**
 * Reads `id`, or shares a read of the same inputs as `sharing` allows, and keeps the newest read's answer. With
 * `withinMs`, a read that has not ended that long after it was sent fails, whether its page is still open or not. One
 * whose answer is dropped is made again, unless the page began afresh since and its parts have read for themselves.
 */
export function read<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  sharing: Sharing,
  withinMs?: number,
): Promise<Outputs[Id]> {
  become(looked(tab, markNow()));
  const key = keyOf(id, inputs);
  const was = kept.get(key);
  const now = Date.now();
  if (shares(was?.latest, sharing, now)) {
    if (withinMs !== undefined) giveUpAfter(was.latest, withinMs, now);
    return was.latest.answer as Promise<Outputs[Id]>;
  }
  const stop = new AbortController();
  const watched: Watch = (asking) => {
    const arrives = watch(asking);
    return (came) => {
      const takes = arrives(came);
      // The answer that had everything taken down is of the new team: whoever reads the same now shares it.
      if (takes && !kept.has(key)) kept.set(key, { latest });
      return takes;
    };
  };
  const send = (): Promise<Outputs[Id]> => {
    const since = tab.began;
    return call(id, inputs, { signal: stop.signal, watch: watched }).catch((error: unknown) => {
      if (error instanceof ApiError && error.code === DROPPED && since === tab.began) return send();
      throw error;
    });
  };
  const answer = send();
  const latest: Latest = { answer, at: now, since: waitedSince(id, inputs) ?? now, stop, settled: false };
  if (withinMs !== undefined) giveUpAfter(latest, withinMs, now);
  kept.set(key, { answered: was?.answered, latest });
  const ended = () => {
    latest.settled = true;
    clearTimeout(latest.limit);
  };
  answer.then(
    (data) => {
      ended();
      // An older read answering late never replaces a newer one's answer.
      if (kept.get(key)?.latest === latest) kept.set(key, { answered: { data, at: Date.now() }, latest });
    },
    // A refusal is the caller's to show; nothing is kept of it.
    ended,
  );
  return answer;
}

/** Starts a read a page is about to make, so its answer is on its way, or kept, when the page draws. */
export function preload<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id]): void {
  // The page's own read shares this one and shows a refusal; a preload has nobody to show it to.
  read(id, inputs, { startedWithinMs: RECENT_MS }).catch(() => undefined);
}

/** How long after a read ends the next is made: always the same, or as the last answer has it (nothing while none has
 * come), which may be not at all. */
export type Wait<T> = number | ((last: T | undefined) => number | undefined);

/** One reading: how it may share another, and how many answers the page is still owed, each `inMs` after the last. */
export interface Round {
  readonly sharing: Sharing;
  readonly owed?: { readonly answers: number; readonly inMs: number } | undefined;
}

/** The reading after `round`, which ended `answered` or refused, and how long until it: `waitMs`, the page's own wait,
 * or sooner while it is owed an answer. Nothing when neither asks for one. */
export function roundAfter(
  { owed }: Round,
  answered: boolean,
  waitMs: number | undefined,
): { readonly round: Round; readonly inMs: number } | undefined {
  const answers = (owed?.answers ?? 0) - (answered ? 1 : 0);
  if (owed && answers > 0) {
    const round = { sharing: "on-its-way", owed: { ...owed, answers } } as const;
    return { round, inMs: Math.min(owed.inMs, waitMs ?? owed.inMs) };
  }
  return waitMs === undefined ? undefined : { round: { sharing: "on-its-way" }, inMs: waitMs };
}

/**
 * What `id` answers, read again after each answer or refusal when `wait` is given, that long after it. After a refusal
 * a function is asked with the last answer there was, so one refused read never stops the reads after it; handing in
 * another function changes the next wait, never one under way. The wait starts when a read ends, never when it starts:
 * a read slower than the wait would be dropped for the next one, and never be shown. One that has not ended after
 * `GIVE_UP_MS` is a refusal, so a connection gone dead never stops the reads after it.
 */
export function useOperation<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  wait?: Wait<Outputs[Id]>,
): Read<Outputs[Id]> {
  const key = JSON.stringify(inputs);
  // Each reading is a new object: the first, the timer's next, or one `reload()` asked for.
  const [round, setRound] = useState<Round>({ sharing: "on-its-way" });
  const [state, setState] = useState<Omit<Read<Outputs[Id]>, "reload" | "reloadAndAgainIn">>(() => {
    const last = keptWithTime(id, inputs);
    return { data: last?.data, last, loading: true };
  });
  // A `reload()` for something else, soon after a change, is not yet the read that change is owed.
  const reload = useCallback(
    () => setRound(({ owed }) => ({ sharing: "never", owed: owed && { ...owed, answers: 2 } })),
    [],
  );
  const reloadAndAgainIn = useCallback(
    (inMs: number) => setRound({ sharing: "never", owed: { answers: 2, inMs } }),
    [],
  );
  const repeats = wait !== undefined;
  // A number that changes starts the wait anew; a function is a new one on each draw, and must not.
  const everyMs = typeof wait === "number" ? wait : undefined;
  const waitAfter = useEffectEvent((last: Answered<Outputs[Id]> | undefined) =>
    typeof wait === "function" ? wait((last ?? state.last)?.data) : wait,
  );
  useEffect(() => {
    let current = true;
    let next: ReturnType<typeof setTimeout> | undefined;
    const ended = (now: { data: Outputs[Id]; last: Answered<Outputs[Id]> } | { error: ApiError }) => {
      setState(({ last }) => ({ last, ...now, loading: false }));
      const answer = "last" in now ? now.last : undefined;
      const after = roundAfter(round, answer !== undefined, waitAfter(answer));
      // The timer's own round shares a read on its way, and gives way to a `reload()` made since.
      if (after) next = setTimeout(() => setRound((was) => (was === round ? after.round : was)), after.inMs);
    };
    const asked = JSON.parse(key) as Inputs[Id];
    // A page opening shares a read still on its way (its preload's), so what it draws is never older than the
    // moment it was asked for; `reload()`, after a change, reads afresh.
    read(id, asked, round.sharing, repeats || round.owed ? GIVE_UP_MS : undefined).then(
      (data) => current && ended({ data, last: { data, at: Date.now() } }),
      (error: unknown) => current && ended({ error: asApiError(error) }),
    );
    setState((was) => ({ ...was, loading: true, since: waitedSince(id, asked) }));
    return () => {
      current = false;
      clearTimeout(next);
    };
  }, [id, key, round, repeats, everyMs]);
  return { ...state, reload, reloadAndAgainIn };
}
