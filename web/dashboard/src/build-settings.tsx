"use client";

// A project's own build settings (decision 0098), as `weft projects update --install-command --build-command
// --output-directory --dev-command` sets them: one form for the four, each left empty where the repository or its
// framework should say, sent together so what the form shows is what the project keeps. They apply from its next build.

import { call, type Project } from "@weft/sdk";
import { Button, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { BUILD_SETTINGS, savedBuild } from "./build-words.ts";
import { asApiError } from "./use-operation.ts";

export function BuildSettings({ project, onSaved }: { project: Project; onSaved: () => void }) {
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const values = Object.fromEntries(BUILD_SETTINGS.map(({ key }) => [key, String(form.get(key) ?? "")]));
    setError(undefined);
    setSaved(undefined);
    setPending(true);
    try {
      const updated = await call("projects.update", { name: project.name, ...values });
      setSaved(savedBuild(project.name, updated.build));
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Build settings" className="grid gap-3">
      <p className="text-sm text-muted-foreground">Leave one empty to use what the repository or its framework says.</p>
      <div className="grid gap-3 sm:grid-cols-2">
        {BUILD_SETTINGS.map(({ key, label, placeholder }) => (
          <TextField
            key={key}
            name={key}
            label={label}
            defaultValue={project.build?.[key] ?? ""}
            autoComplete="off"
            spellCheck={false}
            placeholder={placeholder}
          />
        ))}
      </div>
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          aria-label="Save build settings"
        >
          {pending ? "Saving…" : "Save"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
}
