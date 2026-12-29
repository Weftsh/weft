"use client";

// The team's cloud accounts on the Servers page (decision 0021), once it has one: each one's region, limit and the
// servers Weft made there, with the most the limit costs a month; near or at the limit, what happens next and a
// one-click raise to two more (decision 0073), and at it why apps stay where they are with a server nearly empty
// (decision 0254); how the autoscaler treats it, saved as it is chosen; a button that makes a server there; and
// disconnecting, after typing the provider, which the API refuses while Weft still runs servers there or holds the
// team's edge address there (decision 0086). Connecting one is a way of adding a server (add-server.tsx). The team's
// edge address follows them (edge.tsx): it needs one of them. What the account bills the team for is left to a person
// (`data-agent-confirm`).

import { call, type Cloud, type Outputs } from "@weft/sdk";
import { Button, Confirm, Notice, RadioField, Words } from "@weft/ui";
import { useState } from "react";

import { AccountSize } from "./account-size.tsx";
import { asApiError } from "./api-error.ts";
import { headroom, limited, made, SCALING, scaled } from "./cloud-words.ts";
import { providerName } from "./providers.ts";
import { useAnswered } from "./current.tsx";
import { DoFirewallTags } from "./do-firewall-tags.tsx";
import { accountSize } from "./size-words.ts";
import { EdgeAddress } from "./edge.tsx";
import { Refused } from "./refused.tsx";
import { Old, useUnanswered, type Unanswered } from "./old-answer.tsx";
import { type Read } from "./use-operation.ts";

function Account({ cloud, onChanged }: { cloud: Cloud; onChanged: () => void }) {
  const [said, setSaid] = useState<string>();
  const [error, setError] = useState<string>();
  const [making, setMaking] = useState(false);
  // A choice is shown from the moment it is made until the accounts are read after it was saved, or it is refused.
  const [choice, setChoice] = useState<{ mode: string; over: Cloud; saved?: boolean }>();
  if (choice && choice.over !== cloud) setChoice(choice.saved ? undefined : { ...choice, over: cloud });
  /** Whether it was done. */
  const act = async (work: () => Promise<string>): Promise<boolean> => {
    setSaid(undefined);
    setError(undefined);
    try {
      setSaid(await work());
      onChanged();
      return true;
    } catch (thrown) {
      setError(asApiError(thrown).message);
      return false;
    }
  };
  const scale = async (mode: string) => {
    setChoice({ mode, over: cloud });
    const saved = await act(async () => scaled(await call("clouds.scaling", { provider: cloud.provider, mode })));
    // Another made meanwhile is not this one's to end.
    setChoice((now) => (now?.mode !== mode ? now : saved ? { ...now, saved } : undefined));
  };
  const make = async () => {
    setMaking(true);
    await act(async () => made(await call("servers.create", { provider: cloud.provider })));
    setMaking(false);
  };
  const sizeChanged = (said: string) => {
    setError(undefined);
    setSaid(said);
    onChanged();
  };
  const raise = (to: number) =>
    act(async () => limited(await call("clouds.limit", { provider: cloud.provider, max_servers: String(to) })));
  const disconnect = async () => {
    await call("clouds.disconnect", { provider: cloud.provider });
    onChanged();
  };
  // A limit kept from an earlier visit may have been raised past what this button would set.
  const answered = useAnswered("clouds.list");
  const running = cloud.servers.length;
  const atMost = cloud.most_a_month;
  const next = headroom(cloud);
  const to = cloud.raise_to;
  const raised = cloud.raised_a_month;
  return (
    <li aria-label={cloud.provider} className="grid gap-4 px-4 py-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <p className="text-sm font-medium">
            {providerName(cloud.provider)} <span className="font-mono text-muted-foreground">{cloud.region}</span>{" "}
            <span className="font-mono text-xs text-muted-foreground">{accountSize(cloud)}</span>
          </p>
          <p className="text-xs text-muted-foreground">
            {running} of at most {cloud.max_servers} servers running ·{" "}
            {atMost ? `up to ${atMost} a month` : "cost unknown"}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="secondary"
            size="sm"
            disabled={making || running >= cloud.max_servers}
            focusableWhenDisabled
            onClick={make}
            data-agent-confirm={`Makes a server in the team's ${cloud.provider} account, which bills the team for it.`}
            aria-label={`${making ? "Making…" : "Make"} a server in ${cloud.provider}`}
          >
            {making ? "Making…" : "Make a server"}
          </Button>
          <AccountSize cloud={cloud} onSaved={sizeChanged} />
          <Confirm
            verb="Disconnect"
            subject={cloud.provider}
            title={`Disconnect ${providerName(cloud.provider)}?`}
            consequence={`Weft forgets ${providerName(cloud.provider)}'s token and makes no more servers there. It is refused while Weft still runs servers there, or holds the edge address there.`}
            action={disconnect}
          />
        </div>
      </div>
      {next ? (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-md bg-muted px-3 py-2 sm:flex-nowrap sm:gap-4">
          <div className="grid min-w-0 gap-1 text-sm">
            <p>{next}</p>
            {cloud.stays?.map((sentence) => (
              <p key={sentence} className="min-w-0 text-muted-foreground">
                <Words text={sentence} />
              </p>
            ))}
          </div>
          {to === undefined ? null : (
            <Button
              size="sm"
              disabled={!answered}
              focusableWhenDisabled
              onClick={() => raise(to)}
              data-agent-confirm={`Weft may then run up to ${to} servers in the account, which bills the team for them.`}
            >
              Raise to {to}
              {raised ? ` · up to ${raised} a month` : ""}
            </Button>
          )}
        </div>
      ) : null}
      {/* Saved as it is chosen, so the choice itself is a person's. */}
      <div data-agent-confirm="Decides whether Weft makes and removes servers in the account by itself.">
        <RadioField
          name={`scaling-${cloud.provider}`}
          label={`Autoscaling in ${providerName(cloud.provider)}`}
          options={SCALING}
          value={choice?.mode ?? cloud.scaling}
          onChange={scale}
        />
      </div>
      {cloud.firewall_tags ? <DoFirewallTags tags={cloud.firewall_tags} /> : null}
      {error ? <Refused text={error} /> : null}
      {said ? <Notice>{said}</Notice> : null}
    </li>
  );
}

interface Props {
  read: Read<readonly Cloud[]>;
  edge: Read<Outputs["edge.show"]>;
  /** How the reads of what is above are going: what is said there is not said again here. */
  above: readonly Unanswered[];
  onChanged: () => void;
}

export function Clouds({ read, edge, above, onChanged }: Props) {
  const going = useUnanswered(read);
  const clouds = read.last?.data;
  // With no account there is nothing on the page to be old.
  if (!clouds?.length) return <Old of={{ error: going.error }} what="These accounts are" above={above} />;
  return (
    <>
      <section aria-labelledby="clouds-heading" className="grid gap-3">
        <h2 id="clouds-heading" className="text-base font-semibold">
          Cloud accounts
        </h2>
        <Old of={going} what="These accounts are" above={above} />
        <ul aria-label="Cloud accounts" className="divide-y divide-border rounded-lg border border-border bg-card">
          {clouds.map((cloud) => (
            <Account key={cloud.provider} cloud={cloud} onChanged={onChanged} />
          ))}
        </ul>
      </section>
      <EdgeAddress clouds={clouds} read={edge} above={[...above, going]} />
    </>
  );
}
