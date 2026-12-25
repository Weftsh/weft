"use client";

// A project's firewall, opened from its two rows on the Access tab, as `weft firewall` drives it (decision 0056): the
// rules, each with a button to take it away, and a form to block an address or range or let one in; and the rate
// limit each address is held to. Routers apply each change within seconds. Each decides who reaches production, so
// every button carries `data-agent-confirm`: a browser agent leaves it to a person.

import { call, type IpRule, type RateLimit } from "@weft/sdk";
import { Button, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { startsFrom } from "./current.tsx";
import { asApiError } from "./use-operation.ts";

/** Runs `change`, saying what went wrong in the API's words, and `onChanged` once it is made. */
function useChange(onChanged: () => void) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  async function run(change: () => Promise<unknown>): Promise<boolean> {
    setError(undefined);
    setPending(true);
    try {
      await change();
      onChanged();
      return true;
    } catch (thrown) {
      setError(asApiError(thrown).message);
      return false;
    } finally {
      setPending(false);
    }
  }
  return { error, pending, run };
}

function AddRule({ name, onAdded }: { name: string; onAdded: () => void }) {
  const { error, pending, run } = useChange(onAdded);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const submitter = (event.nativeEvent as SubmitEvent).submitter as HTMLElement | null;
    const id = submitter?.dataset.action === "allow" ? "firewall.allow" : "firewall.block";
    const range = String(new FormData(form).get("range") ?? "").trim();
    if (await run(() => call(id, { name, range }))) form.reset();
  }
  return (
    <form onSubmit={submit} aria-label="Add a firewall rule" className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
        <TextField
          name="range"
          label="Address or range"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="203.0.113.0/24"
          description={
            <Words text="Once any range is let in, every address no rule lets in is refused. A block always wins." />
          }
          hint="Say which address or range."
        />
        {/* Level with the input: its label is 20px tall, then a 6px gap. */}
        <div className="flex gap-2 sm:pt-[26px]">
          <Button
            type="submit"
            data-action="block"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm={`Refuses the address or range on every one of ${name}'s addresses, production too.`}
          >
            Block
          </Button>
          <Button
            type="submit"
            data-action="allow"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm={`Lets in the range, and refuses every address no rule lets in, on production too.`}
          >
            Let in
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}

export function FirewallRules({
  name,
  rules,
  onChanged,
}: {
  name: string;
  rules: readonly IpRule[];
  onChanged: () => void;
}) {
  const { error, run } = useChange(onChanged);
  return (
    <div className="grid gap-4">
      {rules.length ? (
        <ul aria-label="Firewall rules" className="divide-y divide-border rounded-md border border-border">
          {rules.map((rule) => (
            <li key={rule.range} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
              <p className="min-w-0 text-sm">
                {rule.action === "block" ? "Blocked" : "Let in"}{" "}
                <code className="break-all font-mono text-xs text-muted-foreground">{rule.range}</code>
              </p>
              <Button
                size="sm"
                variant="ghost"
                aria-label={`Take away the rule for ${rule.range}`}
                data-agent-confirm={
                  rule.action === "block"
                    ? `Lets ${rule.range} reach ${name} again.`
                    : `Stops letting ${rule.range} in: if no other range is let in, every address is.`
                }
                onClick={() => run(() => call("firewall.remove", { name, range: rule.range }))}
              >
                Take away
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      {error ? <Notice tone="error">{error}</Notice> : null}
      <AddRule name={name} onAdded={onChanged} />
    </div>
  );
}

function LimitForm({ name, limit, onChanged }: { name: string; limit?: RateLimit; onChanged: () => void }) {
  const { error, pending, run } = useChange(onChanged);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const requests = String(data.get("requests") ?? "").trim();
    const per = String(data.get("per") ?? "").trim();
    await run(() => call("firewall.limit", { name, requests, per }));
  }
  return (
    <form onSubmit={submit} aria-label="Set the rate limit" className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_1fr_auto] sm:items-start">
        <TextField
          name="requests"
          label="Requests"
          required
          inputMode="numeric"
          autoComplete="off"
          defaultValue={String(limit?.requests ?? 100)}
          hint="Say how many requests."
        />
        <TextField
          name="per"
          label="In seconds"
          required
          inputMode="numeric"
          autoComplete="off"
          defaultValue={String(limit?.per_seconds ?? 60)}
          hint="Say in how many seconds."
        />
        <div className="flex gap-2 sm:pt-[26px]">
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm={`Answers 429 to any address that sends ${name} more than this.`}
          >
            Set the limit
          </Button>
          {limit ? (
            <Button
              data-agent-confirm={`Lets every address send ${name} as many requests as it likes.`}
              onClick={() => run(() => call("firewall.limit", { name, requests: "off" }))}
            >
              Turn it off
            </Button>
          ) : null}
        </div>
      </div>
      <p className="text-xs text-muted-foreground">
        An address may send them all at once; each counts again after its share of the seconds. Each server counts on
        its own.
      </p>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}

export const FirewallLimit = startsFrom("firewall.show", LimitForm);
