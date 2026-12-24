"use client";

// The SSH key Weft holds for a server it reaches over SSH (decision 0070), on one line of the server's row, which also
// says when the team wants it kept after the install (decision 0251). Rotating takes one press: Weft puts the new key on
// and checks it before the old one comes off, so it never locks itself out. Revoking asks for the server id first: Weft
// forgets the key and takes it off the server, and the agent carries on over its own connection. A server whose key was
// revoked says so, and a new key is made for its owner to add by hand.

import { call, type Server } from "@weft/sdk";
import { Button, Command, Confirm, Notice } from "@weft/ui";
import { useState } from "react";

import { revokedKey, rotatedKey, type KeySaid } from "./server-words.ts";
import { asApiError } from "./use-operation.ts";

export function SshKey({ server, onChanged }: { server: Server; onChanged: () => void }) {
  const [said, setSaid] = useState<KeySaid>();
  const [refused, setRefused] = useState<string>();
  const [rotating, setRotating] = useState(false);
  const { id } = server;
  const held = server.ssh_key === "held";
  const rotateWords = held ? "Rotate key" : "Make a new key";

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
  async function rotate() {
    setRotating(true);
    await change(async () => rotatedKey(await call("servers.rotate_key", { id })));
    setRotating(false);
  }
  const revoke = () => change(async () => revokedKey(await call("servers.revoke_key", { id })));

  return (
    <div className="grid gap-2">
      <p className="flex flex-wrap items-center gap-x-3 gap-y-2 text-sm text-muted-foreground">
        {held
          ? `Weft holds an SSH key of its own for it${server.keeps_ssh_key ? ", and keeps it" : ""}`
          : "Weft holds no SSH key for it"}
        <Button
          variant="link"
          onClick={rotate}
          aria-label={rotating ? `Working… on the key for ${id}` : `${rotateWords} for ${id}`}
          data-agent-confirm={`Changes the SSH key that lets Weft in to ${id}.`}
        >
          {rotating ? "Working…" : rotateWords}
        </Button>
        {held ? (
          <Confirm
            verb="Revoke"
            subject={id}
            name={`Revoke the key for ${id}`}
            title={`Revoke the SSH key for ${id}?`}
            consequence="Weft forgets the key and takes it off the server. The agent carries on over its own connection. Install and rotate need a new key added by hand after."
            confirmLabel="Revoke key"
            triggerVariant="danger"
            action={revoke}
          />
        ) : null}
      </p>
      {said ? <Notice>{said.text}</Notice> : null}
      {said?.command ? (
        <Command caption={said.caption ?? ""} text={said.command} what={`the command for ${id}'s key`} />
      ) : null}
      {refused ? (
        <div className="whitespace-pre-line">
          <Notice tone="error">{refused}</Notice>
        </div>
      ) : null}
    </div>
  );
}
