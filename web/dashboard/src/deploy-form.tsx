"use client";

// Deploying a branch: `deployments.create`, as `weft deploy` calls it. The project's production branch (decision
// 0065), which the field starts with, goes live when its build is ready; any other branch gets its own preview. A
// commit other than the branch's latest waits under "Advanced". Deploying to production is a person's: a browser agent
// deploys a branch the field names, and is refused while it names production's, or none, which deploys production too.

import { call } from "@weft/sdk";
import { Button, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { Advanced } from "./advanced.tsx";
import { Refused } from "./refused.tsx";
import { startsFrom } from "./current.tsx";
import { asApiError } from "./use-operation.ts";

function Form({ name, branch, onDeployed }: { name: string; branch: string; onDeployed: () => void }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  const [typed, setTyped] = useState(branch);
  const production = ["", branch].includes(typed.trim());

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
    <form onSubmit={submit} aria-label="Deploy" className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
      <TextField
        name="branch"
        label="Branch"
        defaultValue={branch}
        onValueChange={setTyped}
        autoComplete="off"
        spellCheck={false}
        description={`${branch} deploys to production; any other branch gets a preview of its own.`}
      />
      <Advanced defaults="the branch's latest commit" className="sm:col-span-2">
        <TextField name="commit" label="Commit" autoComplete="off" spellCheck={false} description="Its full id." />
      </Advanced>
      {/* After Advanced, so a phone has it last; beside the branch from a desktop's width. */}
      <div className="sm:col-start-2 sm:row-start-1 sm:pt-[1.625rem]">
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm={production ? `Deploys ${name} to production.` : undefined}
        >
          {pending ? "Deploying…" : "Deploy"}
        </Button>
      </div>
      {error ? (
        <div className="sm:col-span-2">
          <Refused text={error} />
        </div>
      ) : null}
    </form>
  );
}

export const DeployForm = startsFrom("projects.get", Form);
