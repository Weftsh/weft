"use client";

// One operation's answer, read when a page opens and again on `reload()`: what it answered, or why it refused.
// Answers are kept while the dashboard is open, so a page seen before draws its last answer at once and reads again
// behind it; a read already on its way (a page's preload, another component's) is shared, never sent twice
// (decision 0042, "Fast by construction").

import { ApiError, call, type Inputs, type SessionOperationId } from "@weft/sdk";
import type { Outputs } from "@weft/sdk";
import { useCallback, useEffect, useState } from "react";

import { report } from "../errors/client-errors.ts";

export interface Read<T> {
  readonly data?: T;
  readonly error?: ApiError;
  readonly loading: boolean;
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
  settled: boolean;
}

interface Kept {
  /** The last answer, if any came. */
  readonly data?: unknown;
  /** The newest read. */
  readonly latest?: Latest;
}

const kept = new Map<string, Kept>();

function keyOf(id: SessionOperationId, inputs: unknown): string {
  return `${id} ${JSON.stringify(inputs)}`;
}

/** The answer kept for a read, if one came. */
export function keptAnswer<Id extends SessionOperationId>(id: Id, inputs: Inputs[Id]): Outputs[Id] | undefined {
  return kept.get(keyOf(id, inputs))?.data as Outputs[Id] | undefined;
}

/** How a read may share one already made: never, while it is on its way, or if it was started this recently. */
type Sharing = "never" | "on-its-way" | { readonly startedWithinMs: number };

function shares(latest: Latest | undefined, sharing: Sharing, now: number): latest is Latest {
  if (!latest || sharing === "never") return false;
  if (!latest.settled) return true;
  return sharing !== "on-its-way" && now - latest.at < sharing.startedWithinMs;
}

/** Reads `id`, or shares a read of the same inputs as `sharing` allows, and keeps the newest read's answer. */
export function read<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  sharing: Sharing,
): Promise<Outputs[Id]> {
  const key = keyOf(id, inputs);
  const was = kept.get(key);
  const now = Date.now();
  if (shares(was?.latest, sharing, now)) return was.latest.answer as Promise<Outputs[Id]>;
  const answer = call(id, inputs);
  const latest: Latest = { answer, at: now, settled: false };
  kept.set(key, { data: was?.data, latest });
  answer.then(
    (data) => {
      latest.settled = true;
      // An older read answering late never replaces a newer one's answer.
      if (kept.get(key)?.latest === latest) kept.set(key, { data, latest });
    },
    // A refusal is the caller's to show; nothing is kept of it.
    () => {
      latest.settled = true;
    },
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
 * ends, never when it starts: a read slower than the wait would be dropped for the next one, and never be shown.
 */
export function useOperation<Id extends SessionOperationId>(
  id: Id,
  inputs: Inputs[Id],
  everyMs?: number,
): Read<Outputs[Id]> {
  const key = JSON.stringify(inputs);
  const [round, setRound] = useState(0);
  const [state, setState] = useState<{ data?: Outputs[Id]; error?: ApiError; loading: boolean }>(() => {
    const data = keptAnswer(id, inputs);
    return data === undefined ? { loading: true } : { data, loading: true };
  });
  const reload = useCallback(() => setRound((n) => n + 1), []);
  useEffect(() => {
    let current = true;
    let next: ReturnType<typeof setTimeout> | undefined;
    const ended = (now: { data: Outputs[Id] } | { error: ApiError }) => {
      setState({ ...now, loading: false });
      if (everyMs !== undefined) next = setTimeout(reload, everyMs);
    };
    setState((was) => ({ ...was, loading: true }));
    // A page opening shares a read still on its way (its preload's), so what it draws is never older than the
    // moment it was asked for; `reload()`, after a change, reads afresh.
    read(id, JSON.parse(key) as Inputs[Id], round === 0 ? "on-its-way" : "never").then(
      (data) => current && ended({ data }),
      (error: unknown) => current && ended({ error: asApiError(error) }),
    );
    return () => {
      current = false;
      clearTimeout(next);
    };
  }, [id, key, round, everyMs, reload]);
  return { ...state, reload };
}
