"use client";

// A project's Settings tab: where in its repository the project lives (Vercel's Root Directory), as `weft projects
// update --root-directory` sets it, from the project's next deploy. What a build runs is not a setting here: it comes
// from vercel.json in that folder, or the framework Weft finds there, and each deploy lists what it did not apply.

import { call, type Project } from "@weft/sdk";
import { Button, Card, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./use-operation.ts";

function RootDirectory({ project, onSaved }: { project: Project; onSaved: () => void }) {
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const field = event.currentTarget.elements.namedItem("root_directory");
    if (!(field instanceof HTMLInputElement)) return;
    setError(undefined);
    setSaved(undefined);
    setPending(true);
    try {
      const updated = await call("projects.update", { name: project.name, root_directory: field.value });
      // As the API keeps it: `apps/web/` is saved as `apps/web`, and `/` as the repository's root.
      field.value = updated.root_directory ?? "";
      const where = updated.root_directory ? `\`${updated.root_directory}\`` : "the repository's root";
      setSaved(`Saved: ${project.name} builds from ${where} from its next deploy.`);
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Root directory" className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
        <TextField
          name="root_directory"
          label="Root directory"
          defaultValue={project.root_directory ?? ""}
          autoComplete="off"
          spellCheck={false}
          placeholder="apps/web"
          description={<Words text={`The folder in \`${project.repo}\` the app lives in; empty for the repository's root.`} />}
        />
        {/* Level with the input: its label is 20px tall, then a 6px gap. */}
        <div className="sm:pt-[26px]">
          <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
            {pending ? "Saving…" : "Save"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
}

export function Settings({ project, onChanged }: { project: Project; onChanged: () => void }) {
  return (
    <div className="grid gap-6">
      <Card title="Where the app lives">
        <RootDirectory project={project} onSaved={onChanged} />
      </Card>
      <Card title="How it is built">
        <p className="text-sm">
          <Words text="From the repository, as on Vercel: `vercel.json` in the root directory (its install and build commands, output directory, routes and crons), a `Procfile` for long-running processes, or else the framework Weft finds there. Each deployment lists anything it read and did not apply." />
        </p>
      </Card>
    </div>
  );
}
