"use client";

// The team's edge on the Servers page (decision 0086), under its cloud accounts, which it needs: where every app
// answers now, at the one address and the servers holding it, or at their own servers'; a button per account that
// turns it on there, and one that turns it off once the address is typed, since a custom domain pointed at it stops
// reaching the apps when the address is given back. It is read again whenever the cloud accounts are, so the holder
// a pass chooses shows without reloading the page.

import { call, type Cloud } from "@weft/sdk";
import { Badge, Button, Confirm, Notice, Words } from "@weft/ui";
import { useEffect, useState } from "react";

import { providerName } from "./cloud-words.ts";
import { edgeBadge, standing, turnedOff, turnedOn } from "./edge-words.ts";
import { asApiError, useOperation } from "./use-operation.ts";

export function EdgeAddress({ clouds }: { clouds: readonly Cloud[] }) {
  const read = useOperation("edge.show", {});
  const { reload } = read;
  const [said, setSaid] = useState<string>();
  const [error, setError] = useState<string>();
  const [turning, setTurning] = useState(false);
  useEffect(reload, [clouds, reload]);
  if (read.error) return <Notice tone="error">{read.error.message}</Notice>;
  if (!read.data) return null;
  const { edge } = read.data;
  const on = edge !== undefined && edge.ending === undefined;
  const status = edgeBadge(edge);
  const turnOn = async (cloud: string) => {
    setTurning(true);
    setSaid(undefined);
    setError(undefined);
    try {
      setSaid(turnedOn(await call("edge.enable", { cloud })));
      reload();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
    setTurning(false);
  };
  const turnOff = async () => {
    setSaid(turnedOff(await call("edge.disable", {})));
    reload();
  };
  return (
    <section aria-labelledby="edge-heading" className="grid gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <h2 id="edge-heading" className="text-base font-semibold">
          Edge address
        </h2>
        {status ? <Badge tone={status.tone}>{status.label}</Badge> : null}
      </div>
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-card px-4 py-3">
        <p className="min-w-0 flex-1 basis-60 break-words text-sm">
          <Words text={standing(edge)} />
        </p>
        {on ? (
          <Confirm
            verb="Turn off"
            subject={edge.address}
            title="Turn edge mode off?"
            consequence={`Every app answers at its own server's address again, and Weft's names point there. ${edge.address} is given back two minutes after the last of them has left it, for another customer to have: a custom domain whose A record holds it stops reaching your apps until the record is changed.`}
            action={turnOff}
          />
        ) : edge === undefined ? (
          <div className="flex flex-wrap gap-2">
            {clouds.map((cloud) => (
              <Button
                key={cloud.provider}
                variant="secondary"
                size="sm"
                disabled={turning}
                onClick={() => turnOn(cloud.provider)}
                data-agent-confirm="Every app answers at one address the account holds, and Weft's names point there."
              >
                Turn on in {providerName(cloud.provider)}
              </Button>
            ))}
          </div>
        ) : null}
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {said ? <Notice>{said}</Notice> : null}
    </section>
  );
}
