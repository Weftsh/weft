"use client";

// A heading with the one action its page or section offers beside it: a button that opens the action's form in
// place, under the heading, and closes it again. What a page is for (its list) leads; the form for a rarer action
// takes room only when asked for, and is open from the start when there is nothing else to do, an empty list
// (CLAUDE.md, "Every pixel of the dashboard earns its keep"). Once open it stays open until closed, so what an
// action answered stays in sight.

import { Button } from "@weft/ui";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

export function Reveal({
  heading,
  action,
  openAtFirst = false,
  quiet = false,
  children,
}: {
  heading: ReactNode;
  /** The button's words, which name the action: "New project". */
  action: string;
  /** Open without being asked, while there is nothing else to do. */
  openAtFirst?: boolean;
  /** A section's action, beside the page's own: its button never takes the primary colour. */
  quiet?: boolean;
  children: ReactNode;
}) {
  const id = useId();
  const [chosen, choose] = useState<boolean>();
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (openAtFirst) choose((was) => was ?? true);
  }, [openAtFirst]);
  const open = chosen ?? openAtFirst;
  function toggle() {
    choose(!open);
    // Opened by the person: where they type comes into focus.
    if (!open) requestAnimationFrame(() => panel.current?.querySelector<HTMLElement>("input, textarea")?.focus());
  }
  return (
    <div className="grid gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        {heading}
        <Button variant={open || quiet ? "secondary" : "primary"} aria-expanded={open} aria-controls={id} onClick={toggle}>
          {action}
        </Button>
      </div>
      <div id={id} ref={panel} className={open ? "min-w-0" : "hidden"}>
        {open ? children : null}
      </div>
    </div>
  );
}
