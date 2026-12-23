"use client";

// A command or script to run somewhere else (on a server, in a terminal): shown whole, wrapped rather than cut
// off, with a button that copies it, named for what it copies (`what`), so a screen reader or a browser agent tells
// one Copy from another. Whether it copied is said in words, which a screen reader announces. One that is `secret` (a
// token shown this once) is left out of what the page tells a browser's AI agent (`data-agent-hidden`, decision 0042).

import { useState } from "react";

import { Button } from "./button.tsx";
import { Words } from "./words.tsx";

export function Command({
  caption,
  text,
  what,
  secret = false,
}: {
  caption: string;
  text: string;
  what: string;
  secret?: boolean;
}) {
  const [copied, setCopied] = useState<boolean>();
  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }
  return (
    <figure className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-2">
      <figcaption className="min-w-0 wrap-anywhere text-sm">
        <Words text={caption} />
      </figcaption>
      {/* Focusable, so a keyboard can scroll a long script. */}
      <pre
        {...(secret ? { "data-agent-hidden": "" } : {})}
        tabIndex={0}
        className="max-h-72 overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-muted px-3 py-2 font-mono text-xs text-foreground"
      >
        {text}
      </pre>
      <div className="flex flex-wrap items-center gap-3">
        <Button size="sm" onClick={copy} aria-label={`Copy ${what}`}>
          Copy
        </Button>
        <span role="status" className="text-xs text-muted-foreground">
          {copied === true ? "Copied." : null}
          {copied === false ? "This browser would not copy it: select the text and copy it yourself." : null}
        </span>
      </div>
    </figure>
  );
}
