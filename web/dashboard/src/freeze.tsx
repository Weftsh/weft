"use client";

// When a project's apps freeze once nobody opens them, changed in place from its line on the Settings tab: previews
// and production apart, as `weft projects update --freeze-previews --freeze-production` sets it, at once (decision
// 0051). The line above the choices is the trade a person weighs: memory held against a first request that waits.

import { call, type Freeze, type Project } from "@weft/sdk";
import { Button, Notice, RadioField, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import {
  chosen,
  PRODUCTION_CHOICES,
  previewChoices,
  productionChange,
  productionChoice,
  savedFreeze,
} from "./freeze-words.ts";
import { startsFrom } from "./current.tsx";
import { asApiError } from "./use-operation.ts";

/** The minutes for one environment, shown once "Freeze after…" is chosen for it. */
function Minutes({ name, label, value }: { name: string; label: string; value: number }) {
  return (
    <TextField
      name={name}
      label={label}
      defaultValue={String(value)}
      inputMode="numeric"
      pattern="[0-9]+"
      required
      hint="A whole number of minutes."
      autoComplete="off"
      className="w-48"
    />
  );
}

function Form({ project, freeze, onSaved }: { project: Project; freeze: Freeze; onSaved: () => void }) {
  const [previews, setPreviews] = useState<string>(chosen(freeze.previews));
  const [production, setProduction] = useState<string>(productionChoice(freeze.production));
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const minutes = (name: string) => String(form.get(name) ?? "").trim();
    const freezeProduction = productionChange(freeze.production, production, minutes("production_minutes"));
    setError(undefined);
    setSaved(undefined);
    setPending(true);
    try {
      const updated = await call("projects.update", {
        name: project.name,
        freeze_previews: previews === "minutes" ? minutes("previews_minutes") : previews,
        ...(freezeProduction === undefined ? {} : { freeze_production: freezeProduction }),
      });
      if (updated.freeze) setSaved(savedFreeze(updated.freeze));
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="When apps freeze" className="grid gap-4">
      <p className="text-sm text-muted-foreground">A frozen app holds no memory, and the next request wakes it.</p>
      <div className="grid gap-3">
        <RadioField
          name="previews"
          label="Previews"
          options={previewChoices(freeze)}
          defaultValue={previews}
          onChange={setPreviews}
        />
        {previews === "minutes" ? (
          <Minutes
            name="previews_minutes"
            label="Idle minutes for previews"
            value={freeze.previews_after_minutes ?? freeze.default_previews_after_minutes ?? 15}
          />
        ) : null}
      </div>
      <div className="grid gap-3">
        <RadioField
          name="production"
          label="Production"
          options={PRODUCTION_CHOICES}
          defaultValue={production}
          onChange={setProduction}
        />
        {production === "minutes" ? (
          <Minutes
            name="production_minutes"
            label="Idle minutes for production"
            value={freeze.production_after_minutes ?? 60}
          />
        ) : null}
      </div>
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          aria-label={pending ? "Saving… when apps freeze" : "Save when apps freeze"}
        >
          {pending ? "Saving…" : "Save"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
}

export const FreezeSettings = startsFrom("projects.get", Form);
