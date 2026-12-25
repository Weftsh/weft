"use client";

// One setting changed by one field and Save, as the Settings tab's root directory and production branch are: the
// field shows the value as the API kept it once saved, and a line under it says what the change does. Saving is a
// person's (`data-agent-confirm`), as each such setting changes what production is built from.

import { Button, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { startsFrom } from "./current.tsx";
import { asApiError } from "./use-operation.ts";

export type Saved = { value: string; words: string };

function Field({
  name,
  label,
  value,
  placeholder,
  description,
  consequence,
  save,
  onSaved,
}: {
  name: string;
  label: string;
  value: string;
  placeholder: string;
  description: string;
  /** What saving it changes, in a sentence: what a browser agent is told needs a person. */
  consequence: string;
  save: (value: string) => Promise<Saved>;
  onSaved: () => void;
}) {
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const field = event.currentTarget.elements.namedItem(name);
    if (!(field instanceof HTMLInputElement)) return;
    setError(undefined);
    setSaved(undefined);
    setPending(true);
    try {
      const kept = await save(field.value);
      field.value = kept.value;
      setSaved(kept.words);
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label={label} className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
        <TextField
          name={name}
          label={label}
          defaultValue={value}
          autoComplete="off"
          spellCheck={false}
          placeholder={placeholder}
          description={<Words text={description} />}
        />
        {/* Level with the input: its label is 20px tall, then a 6px gap. */}
        <div className="sm:pt-[26px]">
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm={consequence}
            aria-label={`${pending ? "Saving…" : "Save"} ${label.toLowerCase()}`}
          >
            {pending ? "Saving…" : "Save"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
}

/** Both are the project's. */
export const SettingField = startsFrom("projects.get", Field);
