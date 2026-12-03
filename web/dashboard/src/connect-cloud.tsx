"use client";

// Connect a cloud account so Weft can make servers in it, as `weft clouds connect` does: which provider, where,
// how many servers Weft may run there at most, and the account's token. The token is checked with the provider,
// kept sealed, and never shown again; a browser agent is not let read it back (`data-agent-secret`).

import { call } from "@weft/sdk";
import { Button, Notice, RadioField, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { connected, PROVIDERS } from "./cloud-words.ts";
import { asApiError } from "./use-operation.ts";

export function ConnectCloud({ onConnected }: { onConnected: () => void }) {
  const [error, setError] = useState<string>();
  const [said, setSaid] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const text = (key: string) => String(data.get(key) ?? "").trim();
    setError(undefined);
    setSaid(undefined);
    setPending(true);
    try {
      const cloud = await call("clouds.connect", {
        provider: text("provider"),
        region: text("region"),
        max_servers: text("max_servers"),
        token: text("token"),
      });
      form.reset();
      setSaid(connected(cloud));
      onConnected();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Connect a cloud account" className="grid gap-4">
      <h3 className="text-sm font-semibold">Connect an account</h3>
      <RadioField name="provider" label="Provider" options={PROVIDERS} defaultValue="hetzner" />
      <div className="grid gap-3 sm:grid-cols-2">
        <TextField
          name="region"
          label="Region"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="fsn1"
          description="As the provider names it: fsn1, fra1, ams."
          hint="Say where to make servers."
        />
        <TextField
          name="max_servers"
          label="Most servers"
          required
          defaultValue="3"
          inputMode="numeric"
          pattern="[0-9]+"
          description="Weft never runs more than this there."
          hint="A number of servers."
        />
      </div>
      <TextField
        name="token"
        label="API token"
        required
        secret
        autoComplete="off"
        spellCheck={false}
        description="One that may read and write servers. Kept sealed, and never shown again."
        hint="Paste the account's API token."
      />
      <div>
        <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
          {pending ? "Connecting…" : "Connect"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {said ? <Notice>{said}</Notice> : null}
    </form>
  );
}
