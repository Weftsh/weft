"use client";

// Reads what a project's servers keep of its metrics (decision 0099): a link to each server from the control plane,
// then each server's own router, straight from the browser (it answers anyone holding the link, with no cookie), the
// answers added up. A server that does not answer is named, and the rest are shown without it. Read again every
// minute, with fresh links, since each lasts five.

import { call, type FullMetrics, readLink } from "@weft/sdk";
import { useEffect, useState } from "react";

import { forMinutes, together, whyMissing } from "./full-metrics.ts";
import { asApiError } from "./use-operation.ts";

/** How often the servers are read again, in milliseconds. */
const EVERY_MS = 60_000;

export interface Missing {
  readonly server: string;
  readonly why: string;
}

export interface ServersRead {
  /** What the servers that answered keep, added up; none until read, or when none answered. */
  readonly metrics?: FullMetrics;
  /** How many servers serve the project; none until read. */
  readonly servers?: number;
  /** The servers that did not answer, and why. */
  readonly missing: readonly Missing[];
  /** Why the control plane gave no links. */
  readonly error?: string;
}

/** The last `minutes` of `name`, as its servers keep them. */
export function useFullMetrics(name: string, minutes: number): ServersRead {
  const [state, setState] = useState<ServersRead>({ missing: [] });
  useEffect(() => {
    const stop = new AbortController();
    setState({ missing: [] });
    async function again() {
      try {
        const { links } = await call("metrics.full", { name }, { signal: stop.signal });
        const read = (url: string) => readLink<FullMetrics>(forMinutes(url, minutes), stop.signal);
        const answers = await Promise.allSettled(links.map((link) => read(link.url)));
        if (stop.signal.aborted) return;
        const kept: FullMetrics[] = [];
        const missing: Missing[] = [];
        answers.forEach((answer, index) => {
          if (answer.status === "fulfilled") kept.push(answer.value);
          else missing.push({ server: links[index]?.server ?? "", why: whyMissing(answer.reason) });
        });
        setState({ metrics: together(kept), servers: links.length, missing });
      } catch (thrown) {
        // A read cut short because the tab closed, or asked for other minutes, is no error.
        if (stop.signal.aborted) return;
        setState({ missing: [], error: asApiError(thrown).message });
      }
    }
    void again();
    const every = setInterval(() => void again(), EVERY_MS);
    return () => {
      stop.abort();
      clearInterval(every);
    };
  }, [name, minutes]);
  return state;
}
