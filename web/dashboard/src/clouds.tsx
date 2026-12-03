"use client";

// The team's cloud accounts on the Servers page (decision 0021): each one's region, limit and the servers Weft
// made there; how the autoscaler treats it, saved as it is chosen; a button that makes a server there; and
// disconnecting, after typing the provider, which the API refuses while Weft still runs servers there. Below
// them, the form that connects another.

import { call, type Cloud } from "@weft/sdk";
import { Button, Card, Confirm, Notice, RadioField } from "@weft/ui";
import { useState } from "react";

import { made, providerName, SCALING, scaled } from "./cloud-words.ts";
import { ConnectCloud } from "./connect-cloud.tsx";
import { asApiError, type Read } from "./use-operation.ts";

function Account({ cloud, onChanged }: { cloud: Cloud; onChanged: () => void }) {
  const [said, setSaid] = useState<string>();
  const [error, setError] = useState<string>();
  const [making, setMaking] = useState(false);
  const act = async (work: () => Promise<string>) => {
    setSaid(undefined);
    setError(undefined);
    try {
      setSaid(await work());
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  };
  const scale = (mode: string) =>
    act(async () => scaled(await call("clouds.scaling", { provider: cloud.provider, mode })));
  const make = async () => {
    setMaking(true);
    await act(async () => made(await call("servers.create", { provider: cloud.provider })));
    setMaking(false);
  };
  const disconnect = async () => {
    await call("clouds.disconnect", { provider: cloud.provider });
    onChanged();
  };
  const running = cloud.servers.length;
  return (
    <li aria-label={cloud.provider} className="grid gap-4 px-4 py-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <p className="text-sm font-medium">
            {providerName(cloud.provider)} <span className="font-mono text-muted-foreground">{cloud.region}</span>
          </p>
          <p className="text-xs text-muted-foreground">
            {running} of at most {cloud.max_servers} servers running
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="secondary"
            size="sm"
            disabled={making || running >= cloud.max_servers}
            focusableWhenDisabled
            onClick={make}
            aria-label={`Make a server in ${cloud.provider}`}
          >
            {making ? "Making…" : "Make a server"}
          </Button>
          <Confirm
            verb="Disconnect"
            subject={cloud.provider}
            title={`Disconnect ${providerName(cloud.provider)}?`}
            consequence={`Weft forgets ${cloud.provider}'s token and makes no more servers there. It is refused while Weft still runs servers there: destroy them first.`}
            action={disconnect}
          />
        </div>
      </div>
      <RadioField
        name={`scaling-${cloud.provider}`}
        label={`Autoscaling in ${cloud.provider}`}
        options={SCALING}
        defaultValue={cloud.scaling}
        onChange={scale}
      />
      {error ? <Notice tone="error">{error}</Notice> : null}
      {said ? <Notice>{said}</Notice> : null}
    </li>
  );
}

export function Clouds({ read, onChanged }: { read: Read<readonly Cloud[]>; onChanged: () => void }) {
  const clouds = read.data;
  return (
    <Card title="Cloud accounts">
      <div className="grid gap-6">
        <p className="text-sm text-muted-foreground">
          Or let Weft make servers in your own DigitalOcean, Hetzner or Vultr account. They install Weft as they first
          boot, and the autoscaler adds and removes them as load changes, never past the limit you set.
        </p>
        {read.error ? <Notice tone="error">{read.error.message}</Notice> : null}
        {clouds?.length ? (
          <ul aria-label="Cloud accounts" className="divide-y divide-border rounded-md border border-border">
            {clouds.map((cloud) => (
              <Account key={cloud.provider} cloud={cloud} onChanged={onChanged} />
            ))}
          </ul>
        ) : null}
        <ConnectCloud onConnected={onChanged} />
      </div>
    </Card>
  );
}
