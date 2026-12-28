"use client";

// How much memory a project's apps get, changed in place from its line on the Settings tab: production and previews
// apart, as `weft projects update --memory-production --memory-previews` sets it, from the next deploy of each (decision
// 0257). What is no amount, or more than any of the team's servers has, the API refuses in its own words.
// Saving is a person's (`data-agent-confirm`): production with too little keeps being stopped.

import { call, type Memory, type Project } from "@weft/sdk";
import { Button, Notice, TextField } from "@weft/ui";
import { useId, useState, type FormEvent } from "react";

import { asApiError } from "./api-error.ts";
import { startsFrom } from "./current.tsx";
import { memoryChange, NOTHING_CHANGED, savedMemory, typed, WEFTS_MEMORY } from "./memory-words.ts";

function Form({ project, memory, onSaved }: { project: Project; memory: Memory; onSaved: () => void }) {
  // What the fields were filled with, or last saved as: what somebody else sets meanwhile is not this person's change.
  const [stood, setStood] = useState(memory);
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [pending, setPending] = useState(false);
  const hint = useId();

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const change = (environment: keyof Memory) =>
      memoryChange(stood[environment].setting, String(form.get(environment) ?? ""));
    const [production, previews] = [change("production"), change("previews")];
    setError(undefined);
    if (production === undefined && previews === undefined) return setSaved(NOTHING_CHANGED);
    setSaved(undefined);
    setPending(true);
    try {
      const { memory: kept } = await call("projects.update", {
        name: project.name,
        ...(production === undefined ? {} : { memory_production: production }),
        ...(previews === undefined ? {} : { memory_previews: previews }),
      });
      if (kept) {
        // Only what was sent: the other field still holds what it was filled with, whatever the API has by now.
        setStood({
          production: production === undefined ? stood.production : kept.production,
          previews: previews === undefined ? stood.previews : kept.previews,
        });
        const changed = { production, previews };
        setSaved(
          savedMemory(
            (["production", "previews"] as const).filter((e) => changed[e] !== undefined),
            kept,
          ),
        );
      }
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  const field = (environment: keyof Memory, label: string) => (
    <TextField
      name={environment}
      label={label}
      defaultValue={typed(stood[environment].setting)}
      placeholder={String(WEFTS_MEMORY[environment])}
      unit="MB"
      inputMode="numeric"
      autoComplete="off"
      aria-describedby={hint}
    />
  );
  return (
    <form onSubmit={submit} aria-label="Memory" className="grid gap-4">
      <p className="text-sm text-muted-foreground">
        What each running instance may use, and what is set aside for the app on its server. An instance that goes over
        it is stopped and started again.
      </p>
      <div className="grid gap-1.5">
        <div className="grid gap-3 sm:grid-cols-2">
          {field("production", "Production")}
          {field("previews", "Previews")}
        </div>
        <p id={hint} className="text-xs text-muted-foreground">
          From 128 to 65,536. Empty for Weft&apos;s default. A plain Node or Express app runs in 128 MB. Next.js needs
          256 MB or more.
        </p>
      </div>
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm={`${project.name}'s instances get this memory from the next deploy, production's too. One that needs more is stopped and started again.`}
          aria-label={pending ? "Saving… the memory" : "Save the memory"}
        >
          {pending ? "Saving…" : "Save"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
}

export const MemorySettings = startsFrom("projects.get", Form);
