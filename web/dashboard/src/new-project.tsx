"use client";

// Making a project: the same `projects.create` the CLI's `weft projects create` and MCP's tool call. What the API
// says is wrong with a value is shown as it said it, and the form keeps what was typed.

import { call } from "@weft/sdk";
import { Button, Card, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent, type ReactNode } from "react";

import { asApiError } from "./use-operation.ts";

const text = (form: FormData, name: string) => String(form.get(name) ?? "").trim();

/** `other`: the way to make one another way instead, beside the heading. */
export function NewProject({ onMade, other }: { onMade: () => void; other?: ReactNode }) {
  const [error, setError] = useState<string>();
  const [made, setMade] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const values = new FormData(form);
    const root = text(values, "root_directory");
    setPending(true);
    setError(undefined);
    setMade(undefined);
    try {
      const inputs = { name: text(values, "name"), repo: text(values, "repo") };
      const project = await call("projects.create", root ? { ...inputs, root_directory: root } : inputs);
      form.reset();
      setMade(project.name);
      onMade();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <Card title="From a GitHub repository" actions={other}>
      <form onSubmit={submit} aria-label="New project" className="grid gap-4 sm:grid-cols-2">
        <TextField
          name="name"
          label="Name"
          required
          autoComplete="off"
          description="Lowercase letters, digits and single hyphens: it is part of every address the project gets."
          hint="Give the project a name."
        />
        <TextField
          name="repo"
          label="GitHub repository"
          required
          autoComplete="off"
          placeholder="owner/name"
          hint="Say which repository to build, as owner/name."
        />
        <TextField
          name="root_directory"
          label="Root directory"
          autoComplete="off"
          placeholder="apps/web"
          description="Leave it empty unless the app is in a folder of the repository."
          className="sm:col-span-2"
        />
        <div className="grid gap-3 sm:col-span-2">
          {error ? <Notice tone="error">{error}</Notice> : null}
          {made ? <Notice>Made {made}. Deploy it from its page, or with `weft deploy`.</Notice> : null}
          <div>
            <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
              {pending ? "Making…" : "Make project"}
            </Button>
          </div>
        </div>
      </form>
    </Card>
  );
}
