"use client";

// Deploying a branch: `deployments.create`, as `weft deploy` calls it. The project's production branch (decision
// 0065), which the field starts with, goes live when its build is ready; any other branch gets its own preview.

import { call } from "@weft/sdk";
import { Button, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./use-operation.ts";

export function DeployForm({ name, branch, onDeployed }: { name: string; branch: string; onDeployed: () => void }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const values = new FormData(event.currentTarget);
    const branch = String(values.get("branch") ?? "").trim();
    const commit = String(values.get("commit") ?? "").trim();
    setPending(true);
    setError(undefined);
    try {
      await call("deployments.create", { name, ...(branch ? { branch } : {}), ...(commit ? { commit } : {}) });
      onDeployed();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Deploy" className="grid gap-3 sm:grid-cols-[1fr_1fr_auto] sm:items-start">
      <TextField
        name="branch"
        label="Branch"
        defaultValue={branch}
        autoComplete="off"
        spellCheck={false}
        description={`${branch} deploys to production; any other branch gets a preview of its own.`}
      />
      <TextField name="commit" label="Commit" autoComplete="off" description="Its full id; the branch's latest when empty." />
      <div className="sm:pt-[1.625rem]">
        <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
          {pending ? "Deploying…" : "Deploy"}
        </Button>
      </div>
      {error ? (
        <div className="sm:col-span-3">
          <Notice tone="error">{error}</Notice>
        </div>
      ) : null}
    </form>
  );
}
