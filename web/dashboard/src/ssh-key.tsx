"use client";

// The SSH key Weft holds for a server it reaches over SSH (decision 0070), on one line of the server's row. Rotating
// takes one press: Weft puts the new key on and checks it before the old one comes off, so it never locks itself out.
// Revoking takes one: Weft forgets the key and takes it off the server, and the agent carries on over its own
// connection. A server whose key was revoked says so, and a new key is made for its owner to add by hand.

import { call, type Server } from "@weft/sdk";
import { Button, Command, Notice } from "@weft/ui";
import { useState } from "react";

import { revokedKey, rotatedKey, type KeySaid } from "./server-words.ts";
import { asApiError } from "./use-operation.ts";

export function SshKey({
  server,
  onChanged,
}: {
  server: Server;
  onChanged: () => void;
}) {
  const [said, setSaid] = useState<KeySaid>();
  const [refused, setRefused] = useState<string>();
  const { id } = server;
  const held = server.ssh_key === "held";

  async function change(what: () => Promise<KeySaid>) {
    setSaid(undefined);
    setRefused(undefined);
    try {
      setSaid(await what());
      onChanged();
    } catch (thrown) {
      setRefused(asApiError(thrown).message);
    }
  }
  const rotate = () =>
    change(async () => rotatedKey(await call("servers.rotate_key", { id })));
  const revoke = () =>
    change(async () => revokedKey(await call("servers.revoke_key", { id })));

  return (
    <div className="grid gap-2">
      <p className="flex flex-wrap items-center gap-x-3 text-sm text-muted-foreground">
        {held
          ? "Reached over SSH with a key of Weft's own"
          : "Weft holds no SSH key for it"}
        <Button
          variant="link"
          onClick={rotate}
          aria-label={
            held ? `Rotate key for ${id}` : `Make a new key for ${id}`
          }
        >
          {(state) =>
            state.pending ? "Working…" : held ? "Rotate key" : "Make a new key"
          }
        </Button>
        {held ? (
          <Button
            variant="link"
            onClick={revoke}
            aria-label={`Revoke the key for ${id}`}
          >
            {(state) => (state.pending ? "Revoking…" : "Revoke")}
          </Button>
        ) : null}
      </p>
      {said ? <Notice>{said.text}</Notice> : null}
      {said?.command ? (
        <Command caption={said.caption ?? ""} text={said.command} />
      ) : null}
      {refused ? (
        <div className="whitespace-pre-line">
          <Notice tone="error">{refused}</Notice>
        </div>
      ) : null}
    </div>
  );
}
