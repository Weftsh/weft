"use client";

// Whether production is up, beside its address in the project's header (decision 0055). It is drawn once its own read is
// answered, after the header, so its code comes beside that read (`preload.ts`) and is no part of a first visit's budget.

import { Badge } from "@weft/ui";

import { standing } from "./uptime-words.ts";
import { useOperation } from "./use-operation.ts";

/** Whether Weft's checks from outside find production up, beside its address; nothing before the first. */
export function Uptime({ name }: { name: string }) {
  const uptime = useOperation("uptime.get", { name });
  const said = uptime.data ? standing(uptime.data) : undefined;
  if (!said) return null;
  if (!said.detail) {
    return (
      <span title={said.title}>
        <Badge tone={said.tone}>{said.text}</Badge>
      </span>
    );
  }
  // Down: a button anyone can tap, click or reach by keyboard to read since when, in their time zone, and why.
  return (
    <details className="inline-block">
      <summary
        title={said.title}
        aria-label={`${said.text}: show why`}
        className="inline-flex cursor-pointer py-px list-none rounded-full focus-visible:outline-2 [&::-webkit-details-marker]:hidden"
      >
        <Badge tone={said.tone}>{said.text} ▾</Badge>
      </summary>
      <p role="note" className="mt-1 max-w-xs rounded-md border bg-background p-2 text-xs text-foreground">
        {said.detail}
      </p>
    </details>
  );
}
