"use client";

// A one-field name form with submit: used by Networks (and Marketplace provision once a template is Available)
// so the same layout is not copied. The caller runs the create/provision operation and reports success through `done`.

import { Button, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./use-operation.ts";

export function NameCreateForm({
  ariaLabel,
  placeholder,
  submitLabel,
  pendingLabel,
  create,
  done,
}: {
  ariaLabel: string;
  placeholder: string;
  submitLabel: string;
  pendingLabel: string;
  create: (name: string) => Promise<string>;
  done: (message: string) => void;
}) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const name = String(new FormData(event.currentTarget).get("name") ?? "").trim();
    setError(undefined);
    setPending(true);
    try {
      done(await create(name));
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }
  return (
    <form onSubmit={submit} aria-label={ariaLabel} className="grid gap-3">
      <div className="flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1 sm:max-w-xs">
          <TextField
            name="name"
            label="Name"
            required
            autoComplete="off"
            spellCheck={false}
            placeholder={placeholder}
            hint="Lowercase letters, digits and hyphens, up to 30."
          />
        </div>
        <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled className="sm:mt-6">
          {pending ? pendingLabel : submitLabel}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}
