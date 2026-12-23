"use client";

// The figures the charts draw, as a table for a keyboard or a screen reader: every minute the control plane keeps
// (decision 0054), or every hour a project's servers keep (decision 0099), newest first. What the apps used of their
// server is a column only where something measured it.

import type { MinuteView } from "@weft/sdk";

import { count, cpu, latency, size } from "./metrics-words.ts";
import { dayOf } from "./stamp.ts";
import { minuteOf } from "./when.ts";

const optional = (value: number | undefined, say: (n: number) => string) => (value === undefined ? "–" : say(value));

export function Table({
  name,
  minutes,
  hours = false,
}: {
  name: string;
  minutes: readonly MinuteView[];
  hours?: boolean;
}) {
  const measured = minutes.some((m) => m.cpu_ms !== undefined || m.memory_mb !== undefined);
  const heads = ["Time", "Requests", "4xx", "5xx", "p95", "Sent", ...(measured ? ["CPU", "Memory"] : [])];
  return (
    <details className="min-w-0 rounded-lg border border-border bg-card">
      <summary className="cursor-pointer px-4 py-2 text-sm font-medium">
        {hours ? "Every hour" : "Every minute"}
      </summary>
      <div
        tabIndex={0}
        role="region"
        aria-label={`${name}'s ${hours ? "hours" : "minutes"}`}
        className="max-h-80 overflow-auto border-t border-border"
      >
        <table className="w-full text-right text-sm wrap-break-word tabular-nums">
          <thead className="sticky top-0 bg-card text-xs text-muted-foreground">
            <tr>
              {heads.map((head) => (
                <th key={head} scope="col" className="px-3 py-2 font-medium first:text-left">
                  {head}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {[...minutes].reverse().map((m) => (
              <tr key={m.at} className="border-t border-border">
                <th scope="row" className="whitespace-nowrap px-3 py-1 text-left font-normal">
                  {hours ? `${dayOf(m.at)} ${minuteOf(m.at)}` : minuteOf(m.at)}
                </th>
                <td className="px-3 py-1">{count(m.requests)}</td>
                <td className="px-3 py-1">{count(m.client_errors)}</td>
                <td className="px-3 py-1">{count(m.server_errors)}</td>
                <td className="px-3 py-1">{m.requests ? latency(m.p95_us) : "–"}</td>
                <td className="px-3 py-1">{size(m.bytes_out)}</td>
                {measured ? (
                  <>
                    <td className="px-3 py-1">{optional(m.cpu_ms, cpu)}</td>
                    <td className="px-3 py-1">{optional(m.memory_mb, (mb) => `${mb} MB`)}</td>
                  </>
                ) : null}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
  );
}
