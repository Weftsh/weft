"use client";

// Reads what a project's servers keep of its metrics (decision 0099): a link to each server from the control plane,
// then each server's own router, straight from the browser (it answers anyone holding the link, with no cookie), the
// answers added up. A server that does not answer is named, and the rest are shown without it. Read again a minute
// after each round ends, with fresh links, since each lasts five; a round that fails, or that no server answers,
// leaves the last figures, for the page to say that they are old.

import { call, type FullMetrics, readLink } from "@weft/sdk";
import { useEffect, useState } from "react";

import { forMinutes, routersSlow, together, whyMissing } from "./full-metrics.ts";
import { CONTROL_PLANE_SLOW, SLOW_MS, type Unanswered } from "./old-answer.tsx";
import { asApiError } from "./use-operation.ts";

/** How long after a round the servers are read again, in milliseconds. */
const EVERY_MS = 60_000;
/** How long a server's router has to answer before it is named as missing: one silent server never stops the rounds. */
const ROUTER_MS = 60_000;

export interface Missing {
  readonly server: string;
  readonly why: string;
}

/** What the servers answered last, and how the round after it is going, or went. */
export interface ServersRead extends Unanswered {
  /** What the servers that answered keep, added up; none until read, or when none answered. */
  readonly metrics?: FullMetrics;
  /** How many servers serve the project; none until read. */
  readonly servers?: number;
  /** The servers that did not answer, and why. */
  readonly missing: readonly Missing[];
}

/** What the router at `url` answers within `ROUTER_MS`, unless `stop` comes first. */
async function fromRouter(url: string, stop: AbortSignal): Promise<FullMetrics> {
  const late = new AbortController();
  const timer = setTimeout(() => late.abort(), ROUTER_MS);
  try {
    return await readLink<FullMetrics>(url, AbortSignal.any([stop, late.signal]));
  } finally {
    clearTimeout(timer);
  }
}

/** What the page shows once a round has ended with these answers, given what it showed `was`. */
function after(was: ServersRead, answers: readonly PromiseSettledResult<FullMetrics>[], names: readonly string[]) {
  const kept = answers.flatMap((answer) => (answer.status === "fulfilled" ? [answer.value] : []));
  const missing: Missing[] = answers.flatMap((answer, index) =>
    answer.status === "rejected" ? [{ server: names[index] ?? "", why: whyMissing(answer.reason) }] : [],
  );
  if (was.metrics && missing.length > 0 && kept.length === 0) {
    const silent = missing.map((m) => `${m.server} (${m.why})`).join(", ");
    return { ...was, slow: undefined, error: `no server answered: ${silent}` };
  }
  return { metrics: together(kept), servers: names.length, missing, at: Date.now() };
}

/** The last `minutes` of `name`, as its servers keep them. */
export function useFullMetrics(name: string, minutes: number): ServersRead {
  const [state, setState] = useState<ServersRead>({ missing: [] });
  useEffect(() => {
    const stop = new AbortController();
    let next: ReturnType<typeof setTimeout> | undefined;
    let late: ReturnType<typeof setTimeout> | undefined;
    setState({ missing: [] });
    /** Says what is slow once `SLOW_MS` have passed, or at once when the round was late already. */
    function waitFor(what: () => string, already = false): () => boolean {
      let said = already;
      const say = () => {
        said = true;
        setState((was) => ({ ...was, slow: what() }));
      };
      clearTimeout(late);
      if (already) say();
      else late = setTimeout(say, SLOW_MS);
      return () => said;
    }
    async function again() {
      const wasLate = waitFor(() => CONTROL_PLANE_SLOW);
      try {
        const { links } = await call("metrics.full", { name }, { signal: stop.signal });
        if (stop.signal.aborted) return;
        const names = links.map((link) => link.server);
        const waiting = new Set(names);
        if (names.length > 0) waitFor(() => routersSlow([...waiting]), wasLate());
        const answers = await Promise.allSettled(
          links.map((link) =>
            fromRouter(forMinutes(link.url, minutes), stop.signal).finally(() => waiting.delete(link.server)),
          ),
        );
        if (stop.signal.aborted) return;
        setState((was) => after(was, answers, names));
      } catch (thrown) {
        // A read cut short because the tab closed, or asked for other minutes, is no error.
        if (stop.signal.aborted) return;
        const error = asApiError(thrown).message;
        setState((was) => ({ ...was, slow: undefined, error }));
      }
      clearTimeout(late);
      next = setTimeout(() => void again(), EVERY_MS);
    }
    void again();
    return () => {
      stop.abort();
      clearTimeout(next);
      clearTimeout(late);
    };
  }, [name, minutes]);
  return state;
}
