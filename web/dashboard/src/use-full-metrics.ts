"use client";

// Reads what a project's servers keep of its metrics (decision 0099): a link to each server from the control plane,
// then each server's own router, straight from the browser (it answers anyone holding the link, with no cookie), the
// answers added up. A server that does not answer is named, and the rest are shown without it. Read again a minute
// after each round ends, with fresh links, since each lasts five; a round that fails, or that no server answers,
// leaves the last figures, for the page to say that they are old, and to offer the next round at once. The links, and
// each router, have a minute to come: one that never does is not waited for longer, so neither the control plane nor one
// silent server stops the rounds.

import { call, type FullMetrics, readLink } from "@weft/sdk";
import { useEffect, useState } from "react";

import { asApiError, mends } from "./api-error.ts";
import { inDemo } from "./demo.ts";
import { forMinutes, routersSlow, together, whyMissing } from "./full-metrics.ts";
import { CONTROL_PLANE_SLOW, SLOW_MS, type Unanswered } from "./old-answer.tsx";
import { named } from "./use-operation.ts";
import { GIVE_UP_MS, within } from "./within.ts";

/** How long after a round the servers are read again, in milliseconds. */
const EVERY_MS = 60_000;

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

/** What the page shows once a round has ended with these answers, given what it showed `was`. Where no server answered,
 * `again` asks them all once more. */
function after(
  was: ServersRead,
  answers: readonly PromiseSettledResult<FullMetrics>[],
  names: readonly string[],
  again: () => void,
): ServersRead {
  const kept = answers.flatMap((answer) => (answer.status === "fulfilled" ? [answer.value] : []));
  const missing: Missing[] = answers.flatMap((answer, index) =>
    answer.status === "rejected" ? [{ server: names[index] ?? "", why: whyMissing(answer.reason) }] : [],
  );
  const silent = missing.length > 0 && kept.length === 0;
  if (was.metrics && silent) {
    const named = missing.map((m) => `${m.server} (${m.why})`).join(", ");
    return { ...was, slow: undefined, error: `no server answered: ${named}`, again, reading: false };
  }
  const read = { metrics: together(kept), servers: names.length, missing, at: Date.now() };
  return silent ? { ...read, again } : read;
}

/** The last `minutes` of `name`, as its servers keep them. The demo has none to ask, and none is asked for. */
export function useFullMetrics(name: string, minutes: number): ServersRead {
  const [state, setState] = useState<ServersRead>({ missing: [] });
  useEffect(() => {
    const stop = new AbortController();
    let next: ReturnType<typeof setTimeout> | undefined;
    let late: ReturnType<typeof setTimeout> | undefined;
    setState({ missing: [] });
    if (inDemo()) return;
    /** Says what is slow once `SLOW_MS` have passed from now, when it is asked; until then what was said stays. */
    function waitFor(what: () => string) {
      clearTimeout(late);
      late = setTimeout(() => setState((was) => ({ ...was, slow: what() })), SLOW_MS);
    }
    let reading = false;
    const press = () => void again();
    async function again() {
      if (reading) return;
      reading = true;
      clearTimeout(next);
      setState((was) => ({ ...was, reading: true }));
      waitFor(() => CONTROL_PLANE_SLOW);
      try {
        const { links } = await within(GIVE_UP_MS, stop.signal, (signal) => call("metrics.full", { name }, { signal }));
        if (stop.signal.aborted) return;
        const names = links.map((link) => link.server);
        const waiting = new Set(names);
        if (names.length > 0) waitFor(() => routersSlow([...waiting]));
        const answers = await Promise.allSettled(
          links.map(({ server, url }) =>
            within(GIVE_UP_MS, stop.signal, (signal) =>
              readLink<FullMetrics>(forMinutes(url, minutes), signal),
            ).finally(() => waiting.delete(server)),
          ),
        );
        if (stop.signal.aborted) return;
        setState((was) => after(was, answers, names, press));
      } catch (thrown) {
        await named();
        // A read cut short because the tab closed, or asked for other minutes, is no error.
        if (stop.signal.aborted) return;
        const error = asApiError(thrown);
        const failed = {
          slow: undefined,
          error: error.message,
          again: mends(error) ? press : undefined,
          reading: false,
        };
        setState((was) => ({ ...was, ...failed }));
      }
      reading = false;
      clearTimeout(late);
      next = setTimeout(press, EVERY_MS);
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
