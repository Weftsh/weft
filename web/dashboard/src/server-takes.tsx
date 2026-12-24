"use client";

// What a server takes, as `weft servers label` sets it: production apps, previews, builds, or some of them. Weft
// places each app only on a server that takes its kind, and with a bucket builds on those that take builds
// (decision 0094).

import { call, type Server } from "@weft/sdk";
import { Button, CheckboxField, Notice } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { startsFrom } from "./current.tsx";
import { asApiError } from "./use-operation.ts";

const KINDS = [
  { value: "prod", label: "Production apps" },
  { value: "preview", label: "Previews" },
  { value: "build", label: "Builds" },
] as const;

/** "previews and builds", from what the API says the server now takes. */
function described(labels: readonly string[]): string {
  const words = KINDS.filter((kind) => labels.includes(kind.value)).map((kind) => kind.label.toLowerCase());
  return words.length > 1 ? `${words.slice(0, -1).join(", ")} and ${words.at(-1) ?? ""}` : (words[0] ?? "");
}

function TakesForm({ server, onSaved }: { server: Server; onSaved: () => void }) {
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const labels = new FormData(event.currentTarget).getAll("labels").map(String);
    setError(undefined);
    setSaved(undefined);
    try {
      const now = await call("servers.label", { id: server.id, labels: labels.join(",") });
      setSaved(`Saved: ${server.id} takes ${described(now.labels ?? [])}.`);
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }

  return (
    <form onSubmit={submit} aria-label={`What ${server.id} takes`} className="grid gap-2">
      <fieldset className="grid gap-2">
        <legend className="text-sm font-medium">What it takes</legend>
        <p className="text-xs text-muted-foreground">
          Weft places each app only on a server that takes its kind. With a bucket connected, servers that take builds
          build for the others, which take each build from the bucket.
        </p>
        <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
          {KINDS.map((kind) => (
            <CheckboxField
              key={kind.value}
              name="labels"
              value={kind.value}
              label={kind.label}
              defaultChecked={server.labels?.includes(kind.value) ?? false}
            />
          ))}
          <Button type="submit" size="sm" aria-label={`Save what ${server.id} takes`}>
            Save
          </Button>
        </div>
      </fieldset>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
}

export const Takes = startsFrom("servers.list", TakesForm);
