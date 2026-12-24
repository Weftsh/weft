"use client";

// Connecting a server over SSH, as `weft servers connect` does: Weft makes the server a key of its own. The server's
// row then says how to add the key's public half and installs Weft, so the form closes once it is done and says only
// where to look.

import { call } from "@weft/sdk";
import { Button, CheckboxField, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { Advanced } from "./advanced.tsx";
import { Refused } from "./refused.tsx";
import { asApiError } from "./use-operation.ts";

export function ConnectServer({ onConnected }: { onConnected: (said: string) => void }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const fields = new FormData(form);
    const text = (name: string) => String(fields.get(name) ?? "").trim();
    const [host, user, port] = [text("host"), text("user"), text("port")];
    // Sent either way: left out, the API keeps the key.
    const keep_key = fields.has("keep_key");
    setError(undefined);
    setPending(true);
    try {
      const made = await call("servers.connect", {
        host,
        ...(user ? { user } : {}),
        ...(port ? { port } : {}),
        keep_key,
      });
      onConnected(`Connected ${made.id} (${made.ssh}). Add Weft's key to it, then install Weft, from its row below.`);
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Connect a server" className="grid gap-4">
      <TextField
        name="host"
        label="Host"
        required
        autoComplete="off"
        spellCheck={false}
        placeholder="203.0.113.10"
        description="Its address or host name."
        hint="Say which server."
      />
      <Advanced defaults="as root, on SSH's port 22">
        <TextField
          name="user"
          label="User"
          autoComplete="off"
          spellCheck={false}
          placeholder="root"
          description="root, or a user with sudo."
        />
        <TextField
          name="port"
          label="Port"
          autoComplete="off"
          inputMode="numeric"
          placeholder="22"
          description="SSH's."
        />
        <div className="sm:col-span-2">
          <CheckboxField
            name="keep_key"
            value="yes"
            label="Keep Weft's SSH key after the install"
            description="Nothing routine needs it: builds, deploys and sleep go through the server's agent. For now Weft holds it either way, until you revoke it."
          />
        </div>
      </Advanced>
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm="The server runs the team's apps, and holds their variables."
        >
          {pending ? "Connecting…" : "Connect the server"}
        </Button>
      </div>
      {error ? <Refused text={error} /> : null}
    </form>
  );
}
