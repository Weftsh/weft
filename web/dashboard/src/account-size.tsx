"use client";

// The size of the servers Weft makes in a connected cloud account, on its row: shown beside its region, and changed
// from the sizes the provider offers in the region, each with its vCPUs, memory, disk and monthly price. A change
// applies to the servers made after it; those already made keep their size.

import { call, type Cloud, type CloudSizes } from "@weft/sdk";
import { Button } from "@weft/ui";
import { useState } from "react";

import { money } from "./cloud-words.ts";
import { SizePicker } from "./size-picker.tsx";
import { accountSize } from "./size-words.ts";
import { asApiError } from "./use-operation.ts";

export function AccountSize({ cloud, onSaved }: { cloud: Cloud; onSaved: (said: string, failed?: string) => void }) {
  const [open, setOpen] = useState(false);
  const [offered, setOffered] = useState<CloudSizes>();
  const [choice, setChoice] = useState(accountSize(cloud));
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<string>();

  async function show() {
    setOpen(true);
    setChoice(accountSize(cloud));
    setProblem(undefined);
    try {
      setOffered(await call("clouds.sizes", { provider: cloud.provider }));
    } catch (thrown) {
      setProblem(asApiError(thrown).message);
    }
  }

  async function save() {
    setSaving(true);
    setProblem(undefined);
    try {
      const changed = await call("clouds.size", { provider: cloud.provider, size: choice });
      setOpen(false);
      const each =
        changed.price_cents !== undefined && changed.currency
          ? `, ${money(changed.price_cents, changed.currency)} a month each`
          : "";
      onSaved(
        `${changed.provider} now makes servers of ${accountSize(changed)} from now on${each}; those already made keep their size.`,
      );
    } catch (thrown) {
      setProblem(asApiError(thrown).message);
    } finally {
      setSaving(false);
    }
  }

  if (!open) {
    return (
      <Button variant="secondary" size="sm" onClick={show}>
        Change size<span className="sr-only"> in {cloud.provider}</span>
      </Button>
    );
  }
  return (
    <div
      className="grid w-full min-w-0 gap-2 rounded-md bg-muted px-3 py-3"
      role="group"
      aria-label={`Server size in ${cloud.provider}`}
    >
      <SizePicker
        provider={cloud.provider}
        label={`Server size in ${cloud.provider}`}
        offered={offered}
        value={choice}
        onChange={setChoice}
        description="Applies to the servers Weft makes there from now on; those already made keep their size."
      />
      {problem ? (
        <p role="alert" className="text-sm text-danger">
          {problem}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="primary"
          onClick={save}
          disabled={saving}
          focusableWhenDisabled
          data-agent-confirm="Servers made in the account from now on are of that size, at its price."
        >
          {saving ? "Saving…" : "Save the size"}
        </Button>
        <Button size="sm" onClick={() => setOpen(false)}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
