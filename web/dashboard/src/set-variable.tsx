"use client";

// Setting a variable: `env.set`, as `weft env set` calls it. The value field is marked secret for browser agents,
// and the value is never shown again: the API keeps it sealed, and lists only names.

import { call } from "@weft/sdk";
import { Button, CheckboxField, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./use-operation.ts";

const PLACES: Record<string, string> = { production: "production", preview: "previews" };

export function SetVariable({ name, onSet }: { name: string; onSet: () => void }) {
  const [error, setError] = useState<string>();
  const [done, setDone] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const values = new FormData(form);
    const key = String(values.get("key") ?? "").trim();
    const environments = values.getAll("environments").map(String);
    setError(undefined);
    setDone(undefined);
    if (environments.length === 0) {
      setError("Choose where it applies: production, previews or both.");
      return;
    }
    setPending(true);
    try {
      const value = String(values.get("value") ?? "");
      const changed = await call("env.set", { name, key, value, environments: environments.join(",") });
      form.reset();
      setDone(`Set ${changed.name} for ${changed.environments.map((e) => PLACES[e] ?? e).join(" and ")}. It applies from the next deploy.`);
      onSet();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Set a variable" className="grid gap-4 sm:grid-cols-2">
      <TextField name="key" label="Name" required autoComplete="off" placeholder="DATABASE_URL" hint="Name the variable." />
      <TextField
        name="value"
        label="Value"
        required
        secret
        description="Kept encrypted; never shown again, here or anywhere."
        hint="Give it a value."
      />
      <fieldset className="grid gap-2 sm:col-span-2">
        <legend className="mb-1 text-sm font-medium">Where it applies</legend>
        <div className="flex flex-wrap gap-x-6 gap-y-2">
          <CheckboxField name="environments" value="production" label="Production" defaultChecked />
          <CheckboxField name="environments" value="preview" label="Previews" defaultChecked />
        </div>
      </fieldset>
      <div className="grid gap-3 sm:col-span-2">
        {error ? <Notice tone="error">{error}</Notice> : null}
        {done ? <Notice>{done}</Notice> : null}
        <div>
          <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
            {pending ? "Saving…" : "Save variable"}
          </Button>
        </div>
      </div>
    </form>
  );
}
