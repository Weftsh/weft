"use client";

// Lazy-loaded feedback modal (loaded only when opened so every page stays comfortably under its JS budget).

import { Button, Notice, SelectField, TextField } from "@weft/ui";
import { useEffect, useRef, useState, type FormEvent } from "react";

import { buildFeedbackPayload, submitFeedback, type FeedbackCategory } from "../errors/feedback.ts";

const CATEGORY_OPTIONS: readonly { value: FeedbackCategory; label: string }[] = [
  { value: "bug", label: "Bug report" },
  { value: "idea", label: "Feature idea" },
  { value: "other", label: "Other" },
];

export function FeedbackModal({ onClose }: { onClose: () => void }) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | undefined>();
  const [sent, setSent] = useState(false);
  const dialog = useRef<HTMLDivElement>(null);

  // The keyboard goes into the dialog as it opens, so a screen reader reads it, and back to what opened it.
  useEffect(() => {
    const opener = document.activeElement;
    dialog.current?.focus();
    return () => {
      if (opener instanceof HTMLElement) opener.focus();
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  async function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const rawCategory = String(form.get("category") ?? "bug");
    const category: FeedbackCategory = rawCategory === "idea" || rawCategory === "other" ? rawCategory : "bug";
    const message = String(form.get("message") ?? "");
    const payload = buildFeedbackPayload(
      category,
      message,
      typeof window === "undefined" ? "/" : window.location.pathname,
    );
    if (!payload) {
      setError("Please enter a short description before sending.");
      return;
    }
    setPending(true);
    setError(undefined);
    try {
      await submitFeedback(payload);
      setSent(true);
    } catch (thrown: unknown) {
      setError(thrown instanceof Error ? thrown.message : "Could not send feedback.");
    } finally {
      setPending(false);
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4"
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={dialog}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-labelledby="weft-feedback-title"
        className="grid w-full max-w-md gap-4 rounded-lg border border-border bg-card p-6 text-foreground shadow-lg outline-none"
      >
        <div className="flex items-start justify-between gap-2">
          <div>
            <h2 id="weft-feedback-title" className="text-lg font-semibold">
              Send feedback
            </h2>
            <p className="mt-1 text-sm text-muted-foreground">
              Report a bug or suggest an improvement. Sent with your current page path only.
            </p>
          </div>
          <Button type="button" variant="ghost" size="sm" onClick={onClose} aria-label="Close feedback dialog">
            Close
          </Button>
        </div>

        {sent ? (
          <div className="grid gap-4">
            <Notice tone="note">Thanks — your feedback has been sent.</Notice>
            <div className="flex justify-end">
              <Button type="button" onClick={onClose}>
                Done
              </Button>
            </div>
          </div>
        ) : (
          <form onSubmit={(event) => void onSubmit(event)} className="grid gap-4">
            <SelectField
              name="category"
              label="Category"
              options={CATEGORY_OPTIONS}
              placeholder="Choose a category"
              required
              hint="Choose whether this is a bug report, feature idea, or other."
            />

            <TextField
              name="message"
              label="Details"
              required
              placeholder="What happened, or what would make Weft better?"
              hint="Enter a short description of your feedback."
              onEdit={() => setError(undefined)}
            />

            {error ? <Notice tone="error">{error}</Notice> : null}

            <div className="flex flex-wrap justify-end gap-2">
              <Button type="button" variant="secondary" onClick={onClose} disabled={pending}>
                Cancel
              </Button>
              <Button type="submit" disabled={pending}>
                {pending ? "Sending…" : "Send feedback"}
              </Button>
            </div>
          </form>
        )}
      </div>
    </div>
  );
}
