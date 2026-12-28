"use client";

// Setting a variable: `env.set`, as `weft env set` calls it, which deploys again what each environment it touches runs
// (decision 0109). Values stay encrypted and are never revealed in the browser (decision 0200). An edit is of the whole
// variable: with the value left empty each environment ticked keeps its own, and one unticked loses it, which the row
// asks about before anything is sent (`variable-row.tsx`).

import { call } from "@weft/sdk";
import { Button, CheckboxField, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent, type Ref } from "react";

import { asApiError } from "./api-error.ts";
import { startsFrom } from "./current.tsx";
import { afterSet, takenFrom } from "./variable-words.ts";

interface Setting {
  readonly name: string;
  readonly onSet: () => void;
}

interface Edit extends Setting {
  /** The variable as it is: an empty value keeps the one each environment has. */
  readonly draft: { readonly key: string; readonly environments: readonly string[] };
  readonly onCancel: () => void;
  /** Asked in place of saving, where that would take the value away from the environment `from`: `save` sends it. */
  readonly onTaking: (from: string, save: () => Promise<unknown>) => void;
  readonly saveButton: Ref<HTMLButtonElement>;
}

function VariableForm({ name, onSet, draft, onCancel, onTaking, saveButton }: Setting & Partial<Edit>) {
  const [error, setError] = useState<string>();
  const [done, setDone] = useState<string>();
  const [pending, setPending] = useState(false);
  const editing = draft !== undefined;

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const values = new FormData(form);
    const nextKey = editing ? draft.key : String(values.get("key") ?? "").trim();
    const environments = values.getAll("environments").map(String);
    setError(undefined);
    setDone(undefined);
    if (environments.length === 0) {
      setError("Choose where it applies: production, previews or both.");
      return;
    }
    const value = String(values.get("value") ?? "");
    if (!editing && value.length === 0) {
      setError("Give it a value.");
      return;
    }
    const save = () =>
      call("env.set", {
        name,
        key: nextKey,
        value,
        environments: environments.join(","),
        ...(editing ? { only: true } : {}),
      });
    const from = editing ? takenFrom(draft.environments, environments) : undefined;
    if (from !== undefined) {
      onTaking?.(from, save);
      return;
    }
    setPending(true);
    try {
      const changed = await save();
      if (!editing) form.reset();
      setDone(afterSet(changed));
      onSet();
      onCancel?.();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form
      onSubmit={submit}
      aria-label={editing ? `Edit ${draft.key}` : "Set a variable"}
      className="grid gap-4 sm:grid-cols-2"
    >
      {editing ? (
        <div className="grid gap-1">
          <p className="text-sm font-medium">Name</p>
          <p className="font-mono text-sm">{draft.key}</p>
          <p className="text-xs text-muted-foreground">Name stays the same when you edit.</p>
        </div>
      ) : (
        <TextField
          name="key"
          label="Name"
          required
          autoComplete="off"
          placeholder="DATABASE_URL"
          hint="Name the variable."
        />
      )}
      <TextField
        name="value"
        label="Value"
        required={!editing}
        secret
        description={
          editing
            ? "Leave blank to keep the sealed value. Values stay encrypted and are never revealed in the browser."
            : "Kept encrypted; never revealed in the browser."
        }
        hint={editing ? "New value, or leave blank to keep it." : "Give it a value."}
      />
      <fieldset className="grid gap-2 sm:col-span-2">
        <legend className="mb-1 text-sm font-medium">Where it applies</legend>
        <div className="flex flex-wrap gap-x-6 gap-y-2">
          <CheckboxField
            name="environments"
            value="production"
            label="Production"
            defaultChecked={draft ? draft.environments.includes("production") : true}
          />
          <CheckboxField
            name="environments"
            value="preview"
            label="Previews"
            defaultChecked={draft ? draft.environments.includes("preview") : true}
          />
        </div>
        {editing ? <p className="text-xs text-muted-foreground">Untick one to remove the value there.</p> : null}
      </fieldset>
      <div className="grid gap-3 sm:col-span-2">
        {error ? <Notice tone="error">{error}</Notice> : null}
        {done ? <Notice>{done}</Notice> : null}
        <div className="flex flex-wrap gap-2">
          <Button ref={saveButton} type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
            {pending ? "Saving…" : editing ? "Save changes" : "Save variable"}
          </Button>
          {onCancel ? (
            <Button type="button" variant="secondary" onClick={onCancel}>
              Cancel
            </Button>
          ) : null}
        </div>
      </div>
    </form>
  );
}

/** A new variable. */
export function SetVariable(props: Setting) {
  return <VariableForm {...props} />;
}

/** One there is. */
export const EditVariable = startsFrom<Edit>("env.list", VariableForm);
