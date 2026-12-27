"use client";

// The addresses the team's alerts are mailed to (decision 0100), as `weft alerts` lists them: each confirmed, or
// waiting until someone opens the link mailed there and presses Confirm. Naming one mails it that link; removing one
// stops its mail at once. Only on a control plane that mails alerts: elsewhere they are in the activity log alone.

import { call, type AlertAddressView } from "@weft/sdk";
import { Badge, Button, Card, Confirm, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { AlertSettings } from "./alert-settings.tsx";
import { asApiError } from "./api-error.ts";
import { NotRead } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

function AddAddress({ onAdded }: { onAdded: () => void }) {
  const [error, setError] = useState<string>();
  const [added, setAdded] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const address = String(new FormData(form).get("address") ?? "").trim();
    setError(undefined);
    setAdded(undefined);
    setPending(true);
    try {
      const answer = await call("alerts.add", { address });
      form.reset();
      // The CLI's words, so both say the same.
      setAdded(
        answer.confirmed
          ? `${answer.address} is confirmed already: the team's alerts are mailed there.`
          : `${answer.address} will get alerts once it confirms: a link is on its way, which works for a day.`,
      );
      onAdded();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Mail alerts to an address" className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
        <TextField
          name="address"
          inputMode="email"
          label="Email address"
          required
          autoComplete="email"
          spellCheck={false}
          placeholder="ops@example.com"
          description="A shared inbox or a chat channel's address works best. It gets a link to confirm first."
          hint="Say which address."
        />
        {/* Level with the input: its label is 20px tall, then a 6px gap. */}
        <div className="sm:pt-[26px]">
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm="Whoever reads mail there can have the team's alerts sent to them."
          >
            {pending ? "Mailing…" : "Mail a link"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {added ? <Notice>{added}</Notice> : null}
    </form>
  );
}

function Row({ named, onRemoved }: { named: AlertAddressView; onRemoved: (said: string) => void }) {
  const remove = async () => {
    const answer = await call("alerts.remove", { address: named.address });
    onRemoved(
      answer.removed
        ? `Removed ${answer.address}: no more alerts are mailed there.`
        : `The team does not name ${answer.address}: nothing changed.`,
    );
  };
  const confirmed = named.confirmed_at !== undefined;
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
      <div className="min-w-0">
        <p className="flex flex-wrap items-center gap-2 break-all font-mono text-sm">
          {named.address}
          {confirmed ? null : <Badge>waiting</Badge>}
        </p>
        <p className="text-xs text-muted-foreground">
          {confirmed ? (
            <>
              confirmed <span title={at(named.confirmed_at ?? 0)}>{ago(named.confirmed_at ?? 0)}</span>
            </>
          ) : (
            "nothing is mailed here until someone opens the link mailed to it and presses Confirm"
          )}
        </p>
      </div>
      <Confirm
        verb="Remove"
        subject={named.address}
        title={`Stop mailing ${named.address}?`}
        consequence={`${named.address} gets no more of the team's alerts. They stay in the activity log.`}
        action={remove}
      />
    </li>
  );
}

const EMPTY =
  "No addresses yet: alerts are only in the activity log. Add one above, or with `weft alerts add <address>`.";

export function Alerts() {
  const list = useOperation("alerts.list", {});
  const [said, setSaid] = useState<string>();
  const addresses = list.data;
  const removed = (words: string) => {
    setSaid(words);
    list.reload();
  };
  return (
    <section aria-labelledby="alerts-heading" className="grid gap-3">
      <Reveal
        heading={
          <div className="grid gap-1">
            <h2 id="alerts-heading" className="text-base font-semibold">
              Alerts
            </h2>
            <p className="text-sm text-muted-foreground">
              A server gone offline or back, production down or back up, a Weft release that broke apps, the servers
              limit near, and a takedown.
            </p>
          </div>
        }
        action="Add an address"
        openAtFirst={addresses?.length === 0}
      >
        <Card>
          <AddAddress onAdded={list.reload} />
        </Card>
      </Reveal>
      <NotRead read={list} what="the alert addresses" />
      {said ? <Notice>{said}</Notice> : null}
      {!list.data && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading addresses…
        </p>
      ) : null}
      {addresses?.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          <Words text={EMPTY} />
        </p>
      ) : null}
      {addresses?.length ? (
        <ul aria-label="Addresses" className="divide-y divide-border rounded-lg border border-border bg-card">
          {addresses.map((named) => (
            <Row key={named.address} named={named} onRemoved={removed} />
          ))}
        </ul>
      ) : null}
      <AlertSettings />
    </section>
  );
}
