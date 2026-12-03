"use client";

// Connecting a server over SSH, as `weft servers connect` does: Weft makes the server a key of its own and says
// how to add its public half; installing is then a button on the server's row.

import { call, type ServerConnected } from "@weft/sdk";
import { Button, Command, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./use-operation.ts";

function Connected({ server }: { server: ServerConnected }) {
  // The CLI's words, so both say the same.
  return (
    <div role="status" className="grid gap-3 rounded-md border border-border bg-muted/50 p-3">
      <p className="text-sm">
        Connected <span className="font-mono">{server.id}</span> ({server.ssh}). Weft made it a key of its own.
      </p>
      <Command caption="Add the public half to the server:" text={server.add_key} />
      <p className="text-sm text-muted-foreground">
        Then install Weft on it from its row in the list below. Weft checks the server over SSH first, and installs nothing on one
        that cannot run it.
      </p>
    </div>
  );
}

export function ConnectServer({ onConnected }: { onConnected: () => void }) {
  const [error, setError] = useState<string>();
  const [connected, setConnected] = useState<ServerConnected>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const fields = new FormData(form);
    const text = (name: string) => String(fields.get(name) ?? "").trim();
    const [host, user, port] = [text("host"), text("user"), text("port")];
    setError(undefined);
    setConnected(undefined);
    setPending(true);
    try {
      const made = await call("servers.connect", { host, ...(user ? { user } : {}), ...(port ? { port } : {}) });
      form.reset();
      setConnected(made);
      onConnected();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Connect a server" className="grid gap-4">
      <div className="grid gap-3 sm:grid-cols-[2fr_1fr_6rem]">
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
        <TextField
          name="user"
          label="User"
          autoComplete="off"
          spellCheck={false}
          placeholder="root"
          description="root, or a user with sudo."
        />
        <TextField name="port" label="Port" autoComplete="off" inputMode="numeric" placeholder="22" description="SSH's." />
      </div>
      <div>
        <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
          {pending ? "Connecting…" : "Connect"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {connected ? <Connected server={connected} /> : null}
    </form>
  );
}
