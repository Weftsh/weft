"use client";

// A deployment row's commit: short SHA, its subject beside it (truncated on narrow viewports), and a Weft Button
// that opens the rest of the message when there is one (decision 0199).

import type { Deployment } from "@weft/sdk";
import { Button } from "@weft/ui";
import { useId, useState } from "react";

export function CommitOnRow({ deployment }: { readonly deployment: Deployment }) {
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  if (!deployment.commit && !deployment.commit_title) return null;
  const sha = deployment.commit ? deployment.commit.slice(0, 7) : null;
  const title = deployment.commit_title;
  const body = deployment.commit_body;
  return (
    <div className="grid min-w-0 gap-1">
      <p className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
        {sha ? <span className="shrink-0 font-mono text-xs text-muted-foreground">{sha}</span> : null}
        {title ? (
          <span className="min-w-0 truncate text-sm text-foreground" title={title}>
            {title}
          </span>
        ) : null}
        {body ? (
          <Button
            type="button"
            variant="link"
            size="sm"
            className="h-auto shrink-0 px-0 py-0 text-xs text-muted-foreground"
            aria-expanded={open}
            aria-controls={bodyId}
            onClick={() => setOpen((was) => !was)}
          >
            {open ? "Hide description" : "Show description"}
          </Button>
        ) : null}
      </p>
      {body && open ? (
        <pre
          id={bodyId}
          className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-md bg-muted p-2 font-mono text-xs text-foreground"
        >
          {body}
        </pre>
      ) : null}
    </div>
  );
}
