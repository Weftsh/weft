"use client";

// The team's outbound Standard Webhooks (decision 0209), as `weft webhooks` lists them: each HTTPS address, the
// events it receives and whether it is on. The signing secret is shown once, when an endpoint is added and when
// its secret is rotated, and never in the list.

import { WEBHOOK_EVENTS, call, type WebhookCreated, type WebhookDeliveryView, type WebhookView } from "@weft/sdk";
import { Badge, Button, Card, CheckboxField, Command, Confirm, Notice, TextField, Words, type Tone } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./api-error.ts";
import { NotRead } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

function deliveryTone(status: string): Tone {
  if (status === "succeeded") return "good";
  if (status === "failed" || status === "gave_up") return "bad";
  if (status === "pending" || status === "delivering") return "busy";
  return "neutral";
}

/** Status as a person reads it: `gave_up` → "gave up". */
function deliveryStatus(status: string): string {
  return status.replaceAll("_", " ");
}

function SecretOnce({ url, secret, rotated }: { url: string; secret: string; rotated: boolean }) {
  const words = rotated
    ? `New signing secret for ${url}, shown once. The previous secret has stopped working. Copy it now: it is not listed again.`
    : `Signing secret for ${url}, shown once. Copy it now: it is not listed again.`;
  return (
    <div role="status">
      <Command secret caption={words} text={secret} what={`the signing secret for ${url}`} />
    </div>
  );
}

function AddEndpoint({ onCreated }: { onCreated: (made: WebhookCreated) => void }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const url = String(new FormData(form).get("url") ?? "").trim();
    const events = new FormData(form).getAll("events").map(String).join(",");
    setError(undefined);
    if (events === "") {
      setError("Choose at least one event.");
      return;
    }
    setPending(true);
    try {
      const made = await call("webhooks.create", { url, events });
      form.reset();
      onCreated(made);
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Add a webhook" className="grid gap-3">
      <TextField
        name="url"
        label="URL"
        required
        autoComplete="off"
        spellCheck={false}
        placeholder="https://hooks.example.com/weft"
        description="HTTPS, with no username or password, and not a private or local address."
        hint="Enter an HTTPS endpoint URL."
      />
      <fieldset className="grid gap-2">
        <legend className="text-sm font-medium">Events</legend>
        <div className="flex flex-wrap gap-x-4 gap-y-2">
          {WEBHOOK_EVENTS.map((name) => (
            <CheckboxField key={name} name="events" value={name} label={name} />
          ))}
        </div>
      </fieldset>
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm="Weft POSTs the team's deploy and server events to this address, signed with a secret shown once."
        >
          {pending ? "Adding…" : "Add endpoint"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}

function Deliveries({ id, url }: { id: string; url: string }) {
  const list = useOperation("webhooks.deliveries", { id });
  if (list.error) {
    return (
      <div className="border-t border-border px-4 py-2">
        <NotRead read={list} what={`the deliveries for ${url}`} />
      </div>
    );
  }
  if (!list.data) {
    return (
      <p aria-busy="true" className="border-t border-border px-4 py-2 text-xs text-muted-foreground">
        Loading deliveries…
      </p>
    );
  }
  if (list.data.length === 0) {
    return <p className="border-t border-border px-4 py-2 text-xs text-muted-foreground">No deliveries yet.</p>;
  }
  return (
    <ul aria-label="Deliveries" className="divide-y divide-border border-t border-border">
      {list.data.map((delivery) => (
        <Delivery key={delivery.id} delivery={delivery} />
      ))}
    </ul>
  );
}

function Delivery({ delivery }: { delivery: WebhookDeliveryView }) {
  const tries = delivery.tries === 1 ? "1 try" : `${delivery.tries} tries`;
  const when = delivery.delivered_at ?? delivery.created_at;
  return (
    <li className="grid gap-0.5 px-4 py-2 text-xs">
      <p className="flex flex-wrap items-center gap-2">
        <Badge tone={deliveryTone(delivery.status)}>{deliveryStatus(delivery.status)}</Badge>
        <span className="font-mono">{delivery.event}</span>
        {delivery.last_status_code != null ? (
          <span className="text-muted-foreground">HTTP {delivery.last_status_code}</span>
        ) : null}
        <span className="text-muted-foreground">{tries}</span>
        <span className="text-muted-foreground" title={at(when)}>
          {ago(when)}
        </span>
      </p>
      {delivery.last_error ? <p className="text-muted-foreground">{delivery.last_error}</p> : null}
    </li>
  );
}

function Row({
  hook,
  onChanged,
  onRemoved,
  onSecret,
}: {
  hook: WebhookView;
  onChanged: () => void;
  onRemoved: (said: string) => void;
  onSecret: (url: string, secret: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [note, setNote] = useState<string>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const run = async (work: () => Promise<void>) => {
    setError(undefined);
    setBusy(true);
    try {
      await work();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setBusy(false);
    }
  };
  const toggle = () =>
    run(async () => {
      await call("webhooks.update", { id: hook.id, enabled: hook.enabled ? "off" : "on" });
      onChanged();
    });
  const sendTest = () =>
    run(async () => {
      const answer = await call("webhooks.test", { id: hook.id });
      setNote(`Queued a ${answer.event} delivery.`);
      setRefresh((n) => n + 1);
      setOpen(true);
    });
  const rotate = async () => {
    const answer = await call("webhooks.rotate", { id: hook.id });
    onSecret(hook.url, answer.secret);
  };
  const remove = async () => {
    const answer = await call("webhooks.delete", { id: hook.id });
    onRemoved(answer.deleted ? `Removed ${hook.url}.` : `There is no webhook ${hook.id}.`);
  };
  const power = hook.enabled ? "Turn off" : "Turn on";
  return (
    <li>
      <div className="flex flex-wrap items-start justify-between gap-2 px-4 py-3">
        <div className="min-w-0">
          <p className="flex flex-wrap items-center gap-2 break-all font-mono text-sm">
            {hook.url}
            <Badge tone={hook.enabled ? "good" : "neutral"}>{hook.enabled ? "on" : "off"}</Badge>
          </p>
          <p className="font-mono text-xs text-muted-foreground">{hook.events.join(", ")}</p>
          {hook.left_out_at === undefined ? null : (
            <p className="mt-1 max-w-lg text-xs">
              An event was left out <span title={at(hook.left_out_at)}>{ago(hook.left_out_at)}</span>: 1,000 deliveries
              waited for this webhook already. Check that your receiver did not miss it.
            </p>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            type="button"
            disabled={busy}
            onClick={toggle}
            aria-label={`${power} ${hook.url}`}
            data-agent-confirm={
              hook.enabled
                ? `${hook.url} stops receiving the team's events until it is turned on again.`
                : `${hook.url} receives the team's events again, signed with its secret.`
            }
          >
            {power}
          </Button>
          <Button
            size="sm"
            type="button"
            disabled={busy}
            onClick={sendTest}
            aria-label={`Test ${hook.url}`}
            data-agent-confirm={`Queues a signed test delivery to ${hook.url}.`}
          >
            Test
          </Button>
          <Button
            size="sm"
            type="button"
            variant="ghost"
            aria-expanded={open}
            onClick={() => setOpen((value) => !value)}
            aria-label={`${open ? "Hide" : "Show"} deliveries for ${hook.url}`}
          >
            {open ? "Hide deliveries" : "Deliveries"}
          </Button>
          <Confirm
            verb="Rotate"
            subject={hook.url}
            confirmLabel="Rotate secret"
            title={`Rotate the secret for ${hook.url}?`}
            consequence={`The signing secret for ${hook.url} stops working at once. Copy the new one when it is shown: it is not shown again.`}
            action={rotate}
          />
          <Confirm
            verb="Remove"
            subject={hook.url}
            confirmLabel="Remove endpoint"
            title={`Remove ${hook.url}?`}
            consequence={`${hook.url} receives no more events. Deliveries already queued are not sent.`}
            action={remove}
          />
        </div>
      </div>
      {note ? <p className="px-4 pb-2 text-sm text-muted-foreground">{note}</p> : null}
      {error ? (
        <p role="alert" className="px-4 pb-2 text-sm text-danger">
          {error}
        </p>
      ) : null}
      {open ? <Deliveries key={refresh} id={hook.id} url={hook.url} /> : null}
    </li>
  );
}

interface ShownSecret {
  readonly url: string;
  readonly secret: string;
  readonly rotated: boolean;
}

const EMPTY = "No endpoints yet. Add one above, or with `weft webhooks create --url <url> --event deploy.succeeded`.";

export function Webhooks() {
  const list = useOperation("webhooks.list", {});
  const [secrets, setSecrets] = useState<readonly ShownSecret[]>([]);
  const [said, setSaid] = useState<string>();
  const hooks = list.data;
  const removed = (words: string) => {
    setSaid(words);
    list.reload();
  };
  return (
    <section aria-labelledby="webhooks-heading" className="grid gap-3">
      <Reveal
        heading={
          <div className="grid gap-1">
            <h2 id="webhooks-heading" className="text-base font-semibold">
              Webhooks
            </h2>
            <p className="text-sm text-muted-foreground">
              A signed request (Standard Webhooks) for each deploy that starts or ends, and each server in trouble.
            </p>
          </div>
        }
        action="Add an endpoint"
        openAtFirst={hooks?.length === 0}
      >
        {(done) => (
          <Card>
            <AddEndpoint
              onCreated={(made) => {
                setSecrets((kept) => [...kept, { url: made.url, secret: made.secret, rotated: false }]);
                list.reload();
                done();
              }}
            />
          </Card>
        )}
      </Reveal>
      {secrets.map((shown) => (
        <SecretOnce key={shown.secret} url={shown.url} secret={shown.secret} rotated={shown.rotated} />
      ))}
      <NotRead read={list} what="the webhooks" />
      {said ? <Notice>{said}</Notice> : null}
      {!list.data && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading webhooks…
        </p>
      ) : null}
      {hooks?.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          <Words text={EMPTY} />
        </p>
      ) : null}
      {hooks?.length ? (
        <ul aria-label="Webhooks" className="divide-y divide-border rounded-lg border border-border bg-card">
          {hooks.map((hook) => (
            <Row
              key={hook.id}
              hook={hook}
              onChanged={list.reload}
              onRemoved={removed}
              onSecret={(url, secret) => setSecrets((kept) => [...kept, { url, secret, rotated: true }])}
            />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
