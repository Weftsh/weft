"use client";

// One operation's answer, read when a page opens and again on `reload()`: what it answered, or why it refused.
// Answers are kept while the dashboard is open, so a page seen before draws its last answer at once and reads again
// behind it; a read already on its way (a page's preload, another component's) is shared, never sent twice
// (decision 0042, "Fast by construction").

import { ApiError, call, type Inputs, type SessionOperationId } from "@weft/sdk";
import type { Outputs } from "@weft/sdk";
import { useCallback, useEffect, useState } from "react";

import { report } from "../errors/client-errors.ts";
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
}

/** Whether this refusal is a connection / gateway failure worth reporting after retries are spent. */
function isConnectionFailure(error: ApiError): boolean {
  return error.status === 0 || error.status === 502 || error.status === 503 || error.status === 504;
}

/** An `ApiError` for whatever a call threw: the API's refusal, or the network's failure in words. */
export function asApiError(error: unknown): ApiError {
  if (error instanceof ApiError) {
    if (isConnectionFailure(error)) report(error);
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

function keptWithTime<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id]): Answered<Outputs[Id]> | undefined {
  return kept.get(keyOf(id, inputs))?.answered as Answered<Outputs[Id]> | undefined;
}

/** The answer kept for a read, if one came. */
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
 * `withinMs`, a read that has not ended that long after it was sent fails, whether its page is still open or not.
 */
export function read<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  sharing: Sharing,
  withinMs?: number,
): Promise<Outputs[Id]> {
  const key = keyOf(id, inputs);
  const was = kept.get(key);
  const now = Date.now();
  if (shares(was?.latest, sharing, now)) {
    if (withinMs !== undefined) giveUpAfter(was.latest, withinMs, now);
    return was.latest.answer as Promise<Outputs[Id]>;
  }
  const stop = new AbortController();
  const answer = call(id, inputs, { signal: stop.signal });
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

/**
 * What `id` answers, read again `everyMs` after each answer or refusal when that is given. The wait starts when a read
 * ends, never when it starts: a read slower than the wait would be dropped for the next one, and never be shown. One
 * that has not ended after `GIVE_UP_MS` is a refusal, so a connection gone dead never stops the reads after it.
 */
export function useOperation<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  everyMs?: number,
): Read<Outputs[Id]> {
  const key = JSON.stringify(inputs);
  // Each reading is a new object: the first, the timer's next, or one `reload()` asked for.
  const [round, setRound] = useState<{ readonly sharing: Sharing }>({ sharing: "on-its-way" });
  const [state, setState] = useState<Omit<Read<Outputs[Id]>, "reload">>(() => {
    const last = keptWithTime(id, inputs);
    return { data: last?.data, last, loading: true };
  });
  const reload = useCallback(() => setRound({ sharing: "never" }), []);
  useEffect(() => {
    let current = true;
    let next: ReturnType<typeof setTimeout> | undefined;
    const ended = (now: { data: Outputs[Id]; last: Answered<Outputs[Id]> } | { error: ApiError }) => {
      setState(({ last }) => ({ last, ...now, loading: false }));
      // The timer's own round shares a read on its way, and gives way to a `reload()` made since.
      const again = () => setRound((was) => (was === round ? { sharing: "on-its-way" } : was));
      if (everyMs !== undefined) next = setTimeout(again, everyMs);
    };
    const asked = JSON.parse(key) as Inputs[Id];
    // A page opening shares a read still on its way (its preload's), so what it draws is never older than the
    // moment it was asked for; `reload()`, after a change, reads afresh.
    read(id, asked, round.sharing, everyMs === undefined ? undefined : GIVE_UP_MS).then(
      (data) => current && ended({ data, last: { data, at: Date.now() } }),
      (error: unknown) => current && ended({ error: asApiError(error) }),
    );
    setState((was) => ({ ...was, loading: true, since: waitedSince(id, asked) }));
    return () => {
      current = false;
      clearTimeout(next);
    };
  }, [id, key, round, everyMs]);
  return { ...state, reload };
}
