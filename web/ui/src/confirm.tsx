"use client";

// Asking before something that cannot be undone (decision 0042, rules for browser agents): the dialog says what
// goes, and its button opens only once the thing's name is typed. The button carries `data-agent-confirm`, so the
// UI SDK's agent bridge leaves it to a person. The work runs inside the dialog: it stays open, the button pending,
// until the API answers, and says why when it refuses. A destroy may pass `details` (the exact impact) and a danger
// trigger so it cannot sit beside a safe action as a plain ghost button.

import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { useState, type ReactNode } from "react";

import { buttonClass, type ButtonVariant } from "./button.tsx";
import { cx } from "./cx.ts";
import { inputClass } from "./field.tsx";
import { Words } from "./words.tsx";

export interface ConfirmProps {
  /** The trigger's text, and its accessible name with `subject`: "Remove" → "Remove API_URL". */
  readonly verb: string;
  /** What is about to go, typed to confirm (unless `undoable`): a variable's or a domain's name. */
  readonly subject: string;
  readonly title: string;
  /** What happens, in a sentence, or a line for each thing: it is also what a browser agent is told needs a person. */
  readonly consequence: string;
  readonly action: () => Promise<unknown>;
  /** Exact impact above the consequence: apps, infrastructure, billing. */
  readonly details?: ReactNode;
  /** Another way to do it, a box to tick, under the consequence: ticked, the page gives another `consequence`,
   * and what the button was refused with under the last one is not shown. */
  readonly choice?: ReactNode;
  /** Keeps the button shut, also once the name is typed: while the page does not know the consequence. */
  readonly held?: boolean;
  /** Trigger look; ghost by default. Use danger for irreversible destroys. */
  readonly triggerVariant?: ButtonVariant;
  /** Accessible name of the trigger; defaults to `${verb} ${subject}`. */
  readonly name?: string;
  /** Confirm button label; defaults to `${verb} ${subject}`. */
  readonly confirmLabel?: string;
  /** Whether it is open, where the page draws the button that opens it itself: no trigger is drawn here then. */
  readonly open?: boolean;
  /** It asks to be opened or closed: where `open` is given, the page does so. */
  readonly onOpenChange?: (open: boolean) => void;
  /** What has the focus once it closes, where the button that opened it may be gone by then. */
  readonly focusAfter?: () => HTMLElement | null;
  /** It can be undone at once, so it asks for no name to be typed. */
  readonly undoable?: boolean;
}

export function Confirm({
  verb,
  subject,
  title,
  consequence,
  action,
  details,
  choice,
  held = false,
  triggerVariant = "ghost",
  name,
  confirmLabel,
  open,
  onOpenChange,
  focusAfter,
  undoable = false,
}: ConfirmProps) {
  const [typed, setTyped] = useState("");
  /** The consequence its button was last pressed under. */
  const [pressed, setPressed] = useState<string>();
  const ready = undoable || typed === subject;
  const triggerName = name ?? `${verb} ${subject}`;
  const confirmName = confirmLabel ?? `${verb} ${subject}`;
  // With a `choice` made since, the button does something else than what was refused.
  const stands = !choice || pressed === consequence;
  const changed = (now: boolean) => {
    setTyped("");
    onOpenChange?.(now);
  };
  return (
    <AlertDialog pendingAnnouncement={`${verb} ${subject}…`} open={open} onOpenChange={changed}>
      {open === undefined ? (
        <AlertDialogTrigger className={buttonClass(triggerVariant, "sm")} aria-label={triggerName}>
          {verb}
        </AlertDialogTrigger>
      ) : null}
      <AlertDialogBackdrop className="fixed inset-0 bg-black/40" />
      <AlertDialogContent
        finalFocus={focusAfter}
        className={cx(
          "fixed left-1/2 top-1/2 z-50 grid w-[calc(100%-2rem)] max-w-md grid-cols-[minmax(0,1fr)] -translate-x-1/2 -translate-y-1/2 gap-4",
          // A name may take many lines on a phone: the dialog scrolls rather than leave the screen.
          "max-h-[calc(100dvh-2rem)] overflow-y-auto",
          "rounded-lg border border-border bg-card p-6 text-foreground shadow-lg",
        )}
      >
        <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3">
          <AlertDialogTitle className="min-w-0 wrap-anywhere text-lg font-semibold">{title}</AlertDialogTitle>
          {details ? <div className="min-w-0 wrap-anywhere text-sm text-muted-foreground">{details}</div> : null}
          <AlertDialogDescription
            // Where it can change under who reads it, a screen reader says so.
            aria-live={choice ? "polite" : undefined}
            className="min-w-0 whitespace-pre-line wrap-anywhere text-sm text-muted-foreground"
          >
            {consequence}
          </AlertDialogDescription>
          {choice}
        </div>
        {undoable ? null : (
          <Field className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-1.5">
            <FieldLabel className="min-w-0 text-sm font-medium">
              Type <span className="break-all font-mono">{subject}</span> to confirm
            </FieldLabel>
            <Input
              className={inputClass}
              autoComplete="off"
              spellCheck={false}
              onValueChange={(value) => setTyped(value)}
            />
          </Field>
        )}
        <AlertDialogClose
          value="confirm"
          action={() => {
            setPressed(consequence);
            return action();
          }}
          disabled={!ready || held}
          data-agent-confirm={consequence}
          render={(props, state) => (
            <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3">
              {state.error && stands ? (
                <p role="alert" className="min-w-0 wrap-anywhere text-sm text-danger">
                  {/* The API's words, its commands drawn as code, as every Notice draws them. */}
                  <Words text={state.error instanceof Error ? state.error.message : String(state.error)} />
                </p>
              ) : null}
              <div className="flex flex-wrap justify-end gap-2">
                <AlertDialogClose className={buttonClass("secondary")}>Cancel</AlertDialogClose>
                {/* It says the whole name, however long, on as many lines as the dialog's width asks for. */}
                <button
                  {...props}
                  className={cx(
                    buttonClass("danger"),
                    "h-auto! min-h-10 max-w-full whitespace-normal! py-2 wrap-anywhere",
                  )}
                >
                  {state.pending ? `${confirmName}…` : confirmName}
                </button>
              </div>
            </div>
          )}
        />
      </AlertDialogContent>
    </AlertDialog>
  );
}
