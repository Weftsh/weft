"use client";

// A heading with the one action its page or section offers beside it: a button that opens the action's form in
// place, under the heading, and closes it again. What a page is for (its list) leads; the form for a rarer action
// takes room only when asked for, and is open from the start when there is nothing else to do, an empty list
// (CLAUDE.md, "Every pixel of the dashboard earns its keep"). A form whose answer is then on the page anyway (a new
// row, the section's new state) closes once it is done, saying in a line where it was what it did, so nothing is
// shown twice and an empty form is not left open; a form whose answer is shown once, and only there (a new token),
// stays open until closed.

import { Button, Notice } from "@weft/ui";
import { useCallback, useId, useRef, useState, type ReactNode } from "react";

import { inDemo } from "./demo.ts";

/** What a form calls once it is done and its answer is on the page: closes it, saying `said` in its place. */
export type Done = (said?: string) => void;

export function Reveal({
  heading,
  action,
  name,
  openAtFirst = false,
  quiet = false,
  children,
}: {
  heading: ReactNode;
  /** The button's words, which name the action: "New project". */
  action: string;
  /** The button's name, when its words alone do not tell it from another on the page. */
  name?: string;
  /** Open without being asked, while there is nothing else to do. */
  openAtFirst?: boolean;
  /** A section's action, beside the page's own: its button never takes the primary colour, nor does any in the demo,
   * whose one main button is "Continue with GitHub". */
  quiet?: boolean;
  /** The form; or, for one that closes once done, a function of what it calls then. */
  children: ReactNode | ((done: Done) => ReactNode);
}) {
  const id = useId();
  const [chosen, choose] = useState<boolean>();
  const [said, say] = useState<string>();
  const panel = useRef<HTMLDivElement>(null);
  // Open from the start stays open once the list fills, until the person closes it: React's way to remember what an
  // earlier drawing saw, set as this one draws.
  if (openAtFirst && chosen === undefined) choose(true);
  const open = chosen ?? openAtFirst;
  function toggle() {
    choose(!open);
    say(undefined);
    // Opened by the person: where they type comes into focus.
    if (!open) requestAnimationFrame(() => panel.current?.querySelector<HTMLElement>("input, textarea")?.focus());
  }
  const done = useCallback<Done>(
    (words) => {
      choose(false);
      say(words);
      // The form is gone: whoever typed in it carries on from the button that opened it. Found by its id, since the form
      // is handed this while it draws, where a ref may not be read.
      document.getElementById(`${id}-button`)?.focus();
    },
    [id],
  );
  return (
    <div className="grid gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        {heading}
        <Button
          id={`${id}-button`}
          variant={open || quiet || inDemo() ? "secondary" : "primary"}
          aria-label={name}
          aria-expanded={open}
          aria-controls={id}
          onClick={toggle}
        >
          {action}
        </Button>
      </div>
      {said && !open ? <Notice>{said}</Notice> : null}
      <div id={id} ref={panel} className={open ? "min-w-0" : "hidden"}>
        {open ? (typeof children === "function" ? children(done) : children) : null}
      </div>
    </div>
  );
}
