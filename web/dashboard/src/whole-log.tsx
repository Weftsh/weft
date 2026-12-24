"use client";

// The whole log (decision 0085): every line a project's servers keep, 14 days of it, which the stream above has let
// go of long since. Each server's router answers its own part to a link the control plane signs for five minutes, so
// the page asks for the links only when someone wants them, opens each in a tab of its own, and lets them go as they
// run out rather than offer one that no longer opens.

import { call, type RouterLink } from "@weft/sdk";
import { Button, Notice, Words } from "@weft/ui";
import { useEffect, useState } from "react";

import { asApiError } from "./use-operation.ts";

/** Asks for the links, and forgets them once the first runs out. */
function useWholeLog(name: string) {
  const [links, setLinks] = useState<readonly RouterLink[]>();
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  useEffect(() => {
    if (!links?.length) return;
    const ends = Math.min(...links.map((link) => link.expires_at));
    const timer = setTimeout(() => setLinks(undefined), Math.max(0, ends - Date.now()));
    return () => clearTimeout(timer);
  }, [links]);
  async function ask() {
    setError(undefined);
    setPending(true);
    try {
      setLinks((await call("logs.whole", { name })).links);
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }
  return { links, error, pending, ask };
}

export function WholeLog({ name }: { name: string }) {
  const { links, error, pending, ask } = useWholeLog(name);
  if (links?.length === 0) {
    return <p className="text-sm text-muted-foreground">No server runs {name} yet, so none keeps a whole log.</p>;
  }
  if (links) {
    return (
      <p className="flex flex-wrap items-baseline gap-x-3 text-sm" title="Each link opens the log for five minutes">
        {links.map((link) => (
          <a
            key={link.server}
            href={link.url}
            target="_blank"
            rel="noreferrer"
            className="py-0.5 text-accent underline-offset-4 hover:underline"
          >
            {links.length === 1 ? "Open the whole log" : `Whole log on ${link.server}`}
          </a>
        ))}
        {links.length > 1 ? (
          <span className="text-muted-foreground">
            <Words text={`\`weft logs ${name} --whole\` merges them by time`} />
          </span>
        ) : null}
      </p>
    );
  }
  return (
    <>
      <Button variant="secondary" size="sm" onClick={ask} disabled={pending} focusableWhenDisabled>
        {pending ? "Asking…" : "Whole log"}
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}
