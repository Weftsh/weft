"use client";

// Production's address as an arrival: Open in a new tab, and Copy with brief feedback (same words as domains).
// Accessible names match visible text (axe label-content-name-mismatch); the host link keeps its ↗ so uptime
// steps that find "beside production's address" still match.

import { Button } from "@weft/ui";
import { useState } from "react";

export function LiveUrl({
  url,
  label,
}: {
  url: string;
  /** Short name for aria labels: "production" or a project name. */
  label: string;
}) {
  const host = url.replace(/^https?:\/\//, "");
  const [copied, setCopied] = useState<boolean>();
  async function copy() {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }
  return (
    <span className="inline-flex min-w-0 max-w-full flex-wrap items-center gap-2">
      <a
        href={url}
        target="_blank"
        rel="noreferrer"
        className="min-w-0 max-w-full break-all text-sm text-accent underline-offset-4 hover:underline sm:truncate sm:break-normal"
        title={`${label}: ${url}`}
      >
        {host} ↗
      </a>
      <span className="inline-flex shrink-0 items-center gap-1.5">
        <Button size="sm" variant="secondary" onClick={copy} aria-label={`Copy URL · ${label}`}>
          Copy URL
        </Button>
        <a
          href={url}
          target="_blank"
          rel="noreferrer"
          className="inline-flex h-8 items-center rounded-md border border-border bg-card px-2.5 text-xs font-medium text-foreground hover:bg-muted"
          aria-label={`Open · ${label}`}
        >
          Open
        </a>
        <span role="status" className="text-xs text-muted-foreground">
          {copied === true ? "Copied." : null}
          {copied === false ? "Not copied: select it and copy it yourself." : null}
        </span>
      </span>
    </span>
  );
}
