"use client";

// Adding a server, the Servers page's one action, in the two ways a team can: a box it already has, reached over
// SSH (`weft servers connect`), or its own cloud account, in which Weft makes servers and the autoscaler adds and
// removes them (`weft clouds connect`). One choice, then only the form that choice needs.

import { RadioField } from "@weft/ui";
import { useState } from "react";

import { ConnectCloud } from "./connect-cloud.tsx";
import { ConnectServer } from "./connect-server.tsx";

const WAYS = [
  { value: "ssh", label: "A server you have" },
  { value: "cloud", label: "Servers Weft makes in your cloud" },
] as const;

const SAYS: Record<string, string> = {
  ssh: "Any Linux box Weft can reach over SSH. Weft makes it a key of its own; you add the key, then install Weft from its row.",
  cloud:
    "Your own DigitalOcean, Hetzner or Vultr account. Its servers install Weft as they first boot, and the autoscaler adds and removes them as load changes, never past the limit you set.",
};

/** `onAdded`: what to do once a server or a cloud is added, with what to say of it. */
export function AddServer({ onAdded }: { onAdded: (said: string) => void }) {
  const [way, setWay] = useState<string>("ssh");
  return (
    <div className="grid gap-5">
      <div className="grid gap-2">
        <RadioField name="way" label="Which kind" options={WAYS} defaultValue="ssh" onChange={setWay} />
        <p className="text-xs text-muted-foreground">{SAYS[way]}</p>
      </div>
      {way === "ssh" ? <ConnectServer onConnected={onAdded} /> : <ConnectCloud onConnected={onAdded} />}
    </div>
  );
}
