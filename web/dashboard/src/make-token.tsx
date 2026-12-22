"use client";

// A token for an agent, as `weft tokens create` makes one: it reaches one project's previews, or its production
// too, for some days, and is shown this once, in the CLI's words. The project is picked from the team's own, so a
// token is never made for a name mistyped. Making one is left to a person (`data-agent-confirm`), and the token shown
// is out of a browser agent's sight.

import { call, type TokenMade } from "@weft/sdk";
import { Button, CheckboxField, Command, Notice, SelectField, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { Advanced } from "./advanced.tsx";
import { reaches, stops } from "./token-words.ts";
import { asApiError, useOperation } from "./use-operation.ts";

export function MakeToken({ onMade }: { onMade: () => void }) {
  const [error, setError] = useState<string>();
  const [made, setMade] = useState<TokenMade>();
  const [pending, setPending] = useState(false);
  const projects = useOperation("projects.list", {}).data ?? [];

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const text = (key: string) => String(form.get(key) ?? "").trim();
    setError(undefined);
    setMade(undefined);
    setPending(true);
    try {
      const days = text("days");
      setMade(
        await call("tokens.create", {
          name: text("name"),
          project: text("project"),
          ...(form.get("production") !== null ? { reach: "production" } : {}),
          ...(days ? { days } : {}),
        }),
      );
      onMade();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Make a token for an agent" className="grid gap-4">
      <div className="grid gap-3 sm:grid-cols-2">
        <TextField
          name="name"
          label="Name"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="claude"
          hint="Say what the agent is called."
        />
        <SelectField
          name="project"
          label="Project"
          required
          placeholder="Pick one"
          options={projects.map((project) => ({ value: project.name, label: project.name }))}
          hint="Pick the project it reaches."
        />
      </div>
      <Advanced defaults="it stops in 30 days">
        <TextField
          name="days"
          label="Days"
          defaultValue="30"
          inputMode="numeric"
          pattern="[0-9]+"
          hint="A number of days, at most 365."
        />
      </Advanced>
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
        <CheckboxField name="production" value="yes" label="Production too" />
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm="Whoever holds the token reaches the project, and its production if that is ticked."
        >
          {pending ? "Making…" : "Make a token"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {made ? (
        // The CLI's words, so both say the same.
        <Command
          caption={`Made ${made.name ?? "a token"} (${made.id}): it reaches ${reaches(made)}, ${stops(made)}. Give it to the agent as WEFT_TOKEN. It is shown this once:`}
          secret
          text={made.token}
          what={`the token ${made.name ?? made.id}`}
        />
      ) : null}
    </form>
  );
}
