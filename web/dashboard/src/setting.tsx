"use client";

// One row of a settings list: what it is, how it stands now in words, and the one thing to do about it, either a
// button that acts at once or one that opens the controls in place under the row. A tab of settings reads as a
// few lines a person takes in at a glance, rather than a card and a form for each (CLAUDE.md, "Every pixel of the
// dashboard earns its keep").

import { Button } from "@weft/ui";
import { useId, useState, type ReactNode } from "react";

import { WhenCurrent } from "./current.tsx";

export function Setting({
  label,
  state,
  change,
  action,
  children,
}: {
  label: string;
  /** How it stands now, in words. */
  state: ReactNode;
  /** A button that opens `children` under the row: its words, and its name when the words alone are not enough. */
  change?: { readonly words: string; readonly name?: string };
  /** Or something done at once, with no controls to open. */
  action?: ReactNode;
  children?: ReactNode;
}) {
  const id = useId();
  const [open, setOpen] = useState(false);
  return (
    <li aria-label={label} className="grid gap-3 px-4 py-3.5">
      {/* What an action answers in words stands under its button, and takes at most half the row: how it stands now is read beside it. */}
      <div className="grid gap-x-4 gap-y-1 sm:grid-cols-[8rem_1fr_fit-content(50%)] sm:items-center">
        <p className="text-sm font-medium">{label}</p>
        <div className="min-w-0 text-sm text-muted-foreground">{state}</div>
        <div className="grid justify-items-start gap-2 pt-1 sm:justify-items-end sm:pt-0">
          {change ? (
            <Button
              size="sm"
              aria-expanded={open}
              aria-controls={id}
              aria-label={change.name ?? change.words}
              onClick={() => setOpen(!open)}
            >
              {change.words}
            </Button>
          ) : (
            action
          )}
        </div>
      </div>
      {change ? (
        <div id={id} className={open ? "min-w-0 sm:pl-36" : "hidden"}>
          {open ? <WhenCurrent>{children}</WhenCurrent> : null}
        </div>
      ) : null}
    </li>
  );
}
