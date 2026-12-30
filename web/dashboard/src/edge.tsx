"use client";

// The team's edge on the Servers page (decision 0086), under its cloud accounts, which it needs: where every app
// answers now, at the one address and the servers holding it, or at their own servers'; a button per account that
// turns it on there, and one that turns it off once the address is typed, since a custom domain pointed at it stops
// reaching the apps when the address is given back. The page reads it again as it does the servers, so the holder a
// pass chooses shows without reloading.

import { call, type Cloud, type Outputs } from "@weft/sdk";
import { Badge, Button, Confirm, Notice, Words } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./api-error.ts";
import { providerName } from "./providers.ts";
import { edgeBadge, standing, turnedOff, turnedOn } from "./edge-words.ts";
import { Old, useUnanswered, type Unanswered } from "./old-answer.tsx";
import { type Read } from "./use-operation.ts";

interface Props {
  clouds: readonly Cloud[];
  read: Read<Outputs["edge.show"]>;
  /** How the reads of what is above are going: what is said there is not said again here. */
  above: readonly Unanswered[];
}

export function EdgeAddress({ clouds, read, above }: Props) {
  const { reload } = read;
  const going = useUnanswered(read);
  const [said, setSaid] = useState<string>();
  const [error, setError] = useState<string>();
  const [turning, setTurning] = useState(false);
  const old = <Old of={going} what="The edge address is" above={above} />;
  if (!read.last) return read.error ? old : null;
  const { edge } = read.last.data;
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
      {old}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-card px-4 py-3">
        <p className="min-w-0 flex-1 basis-60 text-sm">
          <Words text={standing(edge)} />
        </p>
        {on ? (
          <Confirm
            verb="Turn off"
            subject={edge.address}
            title="Turn edge mode off?"
            consequence={`Every app answers at its own server's address again, and Weft's names point there. ${edge.address} is given back two minutes later, for another customer to have: a custom domain whose A record holds it stops reaching your apps until the record is changed.`}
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
      {/* Each record to change by hand has a line of its own. */}
      {said ? (
        <div className="whitespace-pre-line">
          <Notice>{said}</Notice>
        </div>
      ) : null}
    </section>
  );
}
