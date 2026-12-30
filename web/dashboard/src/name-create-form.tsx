"use client";

// A name form with submit, for what is made by its name: a network, or a service from the marketplace, which has a field
// more. The caller runs the create/provision operation and reports success through `done`. A refusal keeps what was typed.

import { Button, cx, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent, type ReactNode } from "react";

import { asApiError } from "./api-error.ts";

export function NameCreateForm({
  ariaLabel,
  placeholder,
  submitLabel,
  pendingLabel,
  "data-agent-confirm": confirm,
  create,
  done,
  children,
}: {
  ariaLabel: string;
  placeholder: string;
  submitLabel: string;
  pendingLabel: string;
  /** What its button does that needs a person, for a browser agent. */
  "data-agent-confirm"?: string;
  /** `form` has what `children` hold too. */
  create: (name: string, form: FormData) => Promise<string>;
  done: (message: string) => void;
  /** Fields after the name. */
  children?: ReactNode;
}) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const name = String(form.get("name") ?? "").trim();
    setError(undefined);
    setPending(true);
    try {
      done(await create(name, form));
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }
  return (
    <form onSubmit={submit} aria-label={ariaLabel} className="grid gap-3">
      <div className="flex flex-wrap items-start gap-3">
        {/* With a field after it, each has a line of its own on a phone. */}
        <div className={cx("min-w-0 flex-1 sm:max-w-xs", children ? "basis-full sm:basis-0" : undefined)}>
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
        {children}
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm={confirm}
          className="sm:mt-6"
        >
          {pending ? pendingLabel : submitLabel}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}
