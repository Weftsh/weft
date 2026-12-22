"use client";

// Who may open a project's previews, opened from their row on the Access tab: each one the policy names (share
// links have a row of their own), with a confirm to stop letting them in, and a form to let someone else in, as `weft
// access allow` and `weft access deny` do. Whoever is signed in is checked again on
// their next request, so stopping someone takes effect at once.

import { call } from "@weft/sdk";
import { Button, Confirm, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { describeGrantee } from "./grantees.ts";
import { asApiError } from "./use-operation.ts";

function Allow({ name, onAllowed }: { name: string; onAllowed: () => void }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const who = String(new FormData(form).get("who") ?? "").trim();
    setError(undefined);
    setPending(true);
    try {
      await call("access.allow", { name, who });
      form.reset();
      onAllowed();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Let someone in" className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
        <TextField
          name="who"
          label="Who"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="org:acme"
          description={<Words text="`team-members`, `org:<org>`, `team:<org>/<team>` or `user:<login>`." />}
          hint="Say who to let in."
        />
        {/* Level with the input: its label is 20px tall, then a 6px gap. */}
        <div className="sm:pt-[26px]">
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm={`Whoever it names opens ${name}'s previews.`}
          >
            {pending ? "Letting in…" : "Let in"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}

export function AccessWho({
  name,
  allowed,
  onChanged,
}: {
  name: string;
  allowed: readonly string[];
  onChanged: () => void;
}) {
  const [error, setError] = useState<string>();
  const deny = (who: string) => async () => {
    setError(undefined);
    try {
      await call("access.deny", { name, who });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  };
  return (
    <div className="grid gap-4">
      {allowed.length === 0 ? (
        <p className="text-sm">
          <Words text={`Nobody but bypass tokens: let someone in below, or with \`weft access allow ${name}\`.`} />
        </p>
      ) : (
        <ul aria-label="Let in" className="divide-y divide-border rounded-md border border-border">
          {allowed.map((who) => (
            <li key={who} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
              <div className="min-w-0">
                <p className="text-sm">{describeGrantee(who)}</p>
                <p className="break-all font-mono text-xs text-muted-foreground">{who}</p>
              </div>
              <Confirm
                verb="Stop letting in"
                subject={who}
                title={`Stop letting in ${who}?`}
                consequence={`${describeGrantee(who)} (${who}) can no longer open ${name}'s previews. Anyone already signed in is checked again on their next request.`}
                triggerVariant="danger"
                action={deny(who)}
              />
            </li>
          ))}
        </ul>
      )}
      {error ? <Notice tone="error">{error}</Notice> : null}
      <Allow name={name} onAllowed={onChanged} />
    </div>
  );
}
