"use client";

// One operation's answer, read when a page opens and again on `reload()`: what it answered, or why it refused.
// Answers are kept while the dashboard is open, so a page seen before draws its last answer at once and reads again
// behind it; a read already on its way (a page's preload, another component's) is shared, never sent twice, and so is
// one made as the page opened and answered since (decision 0042, "Fast by construction"). They go, with all that shows,
// once any call's answer says that the session acts for another team, for none, or is over (`whose.ts`). Some are kept in
// the browser too, for the next visit (`kept.ts`).

import {
  ApiError,
  call,
  DROPPED,
  type Inputs,
  type SessionOperationId,
  type Watch,
  type WhoAmI,
  watchCalls,
  watchChanges,
} from "@weft/sdk";
import type { Outputs } from "@weft/sdk";
import { useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";

import { report } from "../errors/client-errors.ts";
import { reads } from "./answered.ts";
import { drawnFromBefore, keep, sweep } from "./kept.ts";
import { markNow } from "./mark.ts";
import { pageOpenedAt } from "./page-opened.ts";
import { oncePainted, paints } from "./painted.ts";
import { type Round, roundAfter, type Sharing, sharingOf, type Wait } from "./rounds.ts";
import { arrived, drew, looked, type Tab, teamOf } from "./whose.ts";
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
/** A part being drawn takes no answer that came longer ago than this. */
const FRESH_MS = 10_000;

interface Latest {
  readonly answer: Promise<unknown>;
  readonly at: number;
  /** What `changes` counted as it was sent. */
  readonly changes: number;
  /** When the oldest of the reads nothing has answered since was sent: this one's `at`, unless it replaced one. */
  readonly since: number;
  /** Cuts it short, for everyone who shares it. */
  readonly stop: AbortController;
  /** What cuts it short, once someone will not wait for it for good. */
  limit?: ReturnType<typeof setTimeout>;
  settled: boolean;
  /** When its answer came: never, for one on its way or refused. */
  came?: number;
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
/** Counts each change this tab sends, and again as it ends. */
let changes = 0;
let changesOnTheirWay = 0;

watchChanges(() => {
  changes += 1;
  changesOnTheirWay += 1;
  return () => {
    changes += 1;
    changesOnTheirWay -= 1;
  };
});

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
  sweep();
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
const watch: Watch = (id, inputs) => {
  become(looked(tab, markNow()));
  asked += 1;
  const question = { id, at: asked, under: tab.mark, began: tab.began };
  const at = Date.now();
  return (answer) => {
    const { tab: now, takes } = arrived(tab, question, answer, markNow());
    become(now);
    const team = teamOf(id, answer);
    const data = answer.status < 300 ? answer.body : undefined;
    if (takes && team !== undefined) keep({ id, inputs, data, team, mark: question.under, at });
    if (takes && answer.status === 401 && id !== "auth.whoami") askWho();
    return takes;
  };
};
watchCalls(watch);

function keptWithTime<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id]): Answered<Outputs[Id]> | undefined {
  // Rule 4 in specs/README.md: what is kept is drawn under the mark it was kept under, and without one not at all.
  if (tab.mark === undefined || tab.mark !== markNow()) return undefined;
  const last = kept.get(keyOf(id, inputs))?.answered ?? fromBefore(id, inputs);
  return last as Answered<Outputs[Id]> | undefined;
}

/** What an earlier visit left of a read, for a tab that knows whose it is. One that began afresh has had news that this
 * may be older than, and draws only what it was answered itself. */
function fromBefore(id: SessionOperationId, inputs: unknown): Answered<unknown> | undefined {
  return tab.told && tab.began === 0 ? drawnFromBefore(id, inputs, tab.told.team) : undefined;
}

/** Hands `draw` who was signed in when this browser last heard, for a page that has just been loaded. Asked right after
 * its first draw, which is the one in the page's file, and from then on its parts draw what is kept of that team. */
export function drawWhoBefore(draw: (me: WhoAmI) => void): void {
  become(looked(tab, markNow()));
  if (tab.told || tab.began > 0) return;
  const me = drawnFromBefore("auth.whoami", {})?.data as WhoAmI | undefined;
  if (!me?.team) return;
  tab = drew(tab, me.team);
  paints(() => draw(me));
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

/** Whether a part being drawn takes this answer and asks nothing: it was asked for as the page opened (or just before,
 * as the link to it was pointed at), came moments ago, and nothing was changed from this tab since it was asked for. */
function isCurrent({ at, came, changes: before }: Latest, now: number): boolean {
  // Rule 4 in specs/README.md, as for `keptWithTime`: without a mark, nothing kept is drawn.
  if (tab.mark === undefined || came === undefined) return false;
  return at >= pageOpenedAt() - RECENT_MS && now - came <= FRESH_MS && changesOnTheirWay === 0 && before === changes;
}

function shares(latest: Latest | undefined, sharing: Sharing, now: number): latest is Latest {
  if (!latest || sharing === "never") return false;
  // One cut short answers nobody any more, also in the moment before it ends.
  if (!latest.settled) return !latest.stop.signal.aborted;
  if (sharing === "as-first-drawn") return isCurrent(latest, now);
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
function readOf<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  sharing: Sharing,
  withinMs?: number,
): Latest {
  become(looked(tab, markNow()));
  const key = keyOf(id, inputs);
  const was = kept.get(key);
  const now = Date.now();
  if (shares(was?.latest, sharing, now)) {
    if (withinMs !== undefined) giveUpAfter(was.latest, withinMs, now);
    return was.latest;
  }
  const stop = new AbortController();
  const watched: Watch = (asking, given) => {
    const arrives = watch(asking, given);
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
  const answer = oncePainted(send);
  const latest: Latest = { answer, at: now, changes, since: waitedSince(id, inputs) ?? now, stop, settled: false };
  if (withinMs !== undefined) giveUpAfter(latest, withinMs, now);
  kept.set(key, { answered: was?.answered, latest });
  const ended = () => {
    latest.settled = true;
    clearTimeout(latest.limit);
  };
  answer.then(
    (data) => {
      ended();
      latest.came = Date.now();
      // An older read answering late never replaces a newer one's answer.
      if (kept.get(key)?.latest === latest) kept.set(key, { answered: { data, at: latest.came }, latest });
    },
    // A refusal is the caller's to show; nothing is kept of it.
    ended,
  );
  return latest;
}

/** What `id` answers, its read shared with another as `sharing` allows. */
export function read<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  sharing: Sharing,
): Promise<Outputs[Id]> {
  return readOf(id, inputs, sharing).answer as Promise<Outputs[Id]>;
}

/** Ends once `auth.whoami` has named a member: at once where it has, or nobody asked. Where it was refused, never: the
 * page says why, or is the sign-in page, and no part of it is there to say anything of its own. */
export async function named(): Promise<void> {
  const { answered, latest } = kept.get(keyOf("auth.whoami", {})) ?? {};
  if (!answered && latest) await latest.answer.catch(() => new Promise(() => undefined));
}

/** The same, with the time the answer came: before now, for one that was already in. As `gone` is aborted, a read still
 * on its way is cut short for all who share it: only for a part that nothing else on a page reads the same as. A refusal
 * waits until it is known who is signed in (`named`): the session may be over, and the page about to go. */
export async function readWithTime<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  sharing: Sharing,
  withinMs?: number,
  gone?: AbortSignal,
): Promise<Answered<Outputs[Id]>> {
  const shared = readOf(id, inputs, sharing, withinMs);
  gone?.addEventListener("abort", () => shared.settled || shared.stop.abort(), { once: true });
  const data = (await shared.answer.catch(async (refused: unknown) => {
    await named();
    throw refused;
  })) as Outputs[Id];
  return { data, at: shared.came ?? Date.now() };
}

/** Starts a read a page is about to make, so its answer is on its way, or kept, when the page draws. */
export function preload<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id]): void {
  // The page's own read shares this one and shows a refusal; a preload has nobody to show it to.
  read(id, inputs, { startedWithinMs: RECENT_MS }).catch(() => undefined);
}

/**
 * What `id` answers, read again after each answer or refusal when `wait` is given, that long after it ended, so a slow
 * read is never dropped for the next one. After a refusal a function is asked with the last answer there was, so one
 * refused read never stops the reads after it; another function changes the next wait, never one under way. One that has
 * not ended after `GIVE_UP_MS` is a refusal, so a dead connection stops none either. `drawn` is false while the page
 * shows nothing of the answer, as one that fills a choice: the page is then never said to be as old as that.
 */
export function useOperation<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  wait?: Wait<Outputs[Id]>,
  { drawn = true }: { drawn?: boolean } = {},
): Read<Outputs[Id]> {
  const key = JSON.stringify(inputs);
  // Each reading is a new object: the first, the timer's next, or one `reload()` asked for.
  const [round, setRound] = useState<Round>({ sharing: "on-its-way" });
  const [state, setState] = useState<Omit<Read<Outputs[Id]>, "reload" | "reloadAndAgainIn">>(() => {
    const last = keptWithTime(id, inputs);
    return { data: last?.data, last, loading: true };
  });
  /** Whether this part has had an answer of its own: until then, what it draws was kept from before. */
  const [current, setCurrent] = useState(false);
  const keptAt = !drawn || current || state.error ? undefined : state.last?.at;
  // As the answer is drawn, so a form that waits for it starts from what it says (`current.tsx`).
  useLayoutEffect(() => reads(id, current, keptAt), [id, current, keptAt]);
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
  /** The inputs last read for: others are something this part has not read yet. */
  const readFor = useRef<string>(undefined);
  useEffect(() => {
    let current = true;
    let next: ReturnType<typeof setTimeout> | undefined;
    const ended = (now: { data: Outputs[Id]; last: Answered<Outputs[Id]> } | { error: ApiError }) => {
      const answer = "last" in now ? now.last : undefined;
      setState(({ last }) => ({ last, ...now, loading: false }));
      if (answer) setCurrent(true);
      const after = roundAfter(round, answer !== undefined, waitAfter(answer));
      // The timer's own round shares a read on its way, and gives way to a `reload()` made since.
      if (after) next = setTimeout(() => setRound((was) => (was === round ? after.round : was)), after.inMs);
    };
    const asked = JSON.parse(key) as Inputs[Id];
    // A page opening shares its preload's read, on its way or just answered, so what it draws is never older than the
    // moment it was opened; `reload()`, after a change, reads afresh.
    const sharing = sharingOf(round, readFor.current !== key);
    readFor.current = key;
    readWithTime(id, asked, sharing, repeats || round.owed ? GIVE_UP_MS : undefined).then(
      (last) => current && ended({ data: last.data, last }),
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
