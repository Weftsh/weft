"use client";

// A project's bypass tokens (`weft bypass`): what opens its protected previews from CI, Playwright or an agent,
// sent in a header. A new token is shown once, as `weft bypass create` shows it, and never again; the list holds
// ids and scopes only. Revoking one cannot be undone, so it asks for the id to be typed.

import { call, type BypassMade, type BypassToken } from "@weft/sdk";
import { Button, Card, CheckboxField, Command, Confirm, Notice, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError, useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

const SCOPES: Record<string, string> = { previews: "Previews", "previews-and-production": "Previews and production" };

function Made({ name, made }: { name: string; made: BypassMade }) {
  const opens = made.scope === "previews" ? "previews" : "previews and production";
  return (
    <div className="grid gap-2">
      {/* The CLI's words, so both say the same. */}
      <Command
        caption={`A bypass token for ${name}'s ${opens}, shown this once: keep it in your CI's secrets. It opens them within seconds, once each server's router has it.`}
        text={made.token}
      />
      <p className="text-xs text-muted-foreground">
        <Words text="Send it in the `x-weft-protection-bypass` header; add `x-weft-set-bypass-cookie: true` to keep it in a browser." />
      </p>
    </div>
  );
}

function MakeToken({ name, onMade }: { name: string; onMade: () => void }) {
  const [error, setError] = useState<string>();
  const [made, setMade] = useState<BypassMade>();
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const production = new FormData(event.currentTarget).get("production") !== null;
    setError(undefined);
    setMade(undefined);
    try {
      setMade(await call("bypass.create", { name, ...(production ? { scope: "previews-and-production" } : {}) }));
      onMade();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <form onSubmit={submit} aria-label="Make a bypass token" className="grid gap-3">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
        <CheckboxField name="production" value="yes" label="Open production too" />
        <Button type="submit" variant="primary">
          Make a token
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {made ? <Made name={name} made={made} /> : null}
    </form>
  );
}

function Row({ name, token, onRevoked }: { name: string; token: BypassToken; onRevoked: () => void }) {
  const revoke = async () => {
    await call("bypass.revoke", { name, id: token.id });
    onRevoked();
  };
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
      <div className="min-w-0">
        <p className="break-all font-mono text-sm">{token.id}</p>
        <p className="text-xs text-muted-foreground">
          {SCOPES[token.scope] ?? token.scope} · <span title={at(token.created_at)}>made {ago(token.created_at)}</span>
        </p>
      </div>
      <Confirm
        verb="Revoke"
        subject={token.id}
        title={`Revoke ${token.id}?`}
        consequence={`Whatever sends ${token.id} (CI, a test run, an agent) can no longer open ${name}'s protected pages, from each router's next refresh. This cannot be undone.`}
        action={revoke}
      />
    </li>
  );
}

export function BypassTokens({ name }: { name: string }) {
  const list = useOperation("bypass.list", { name });
  const tokens = list.data?.tokens;
  return (
    <Card title="Bypass tokens">
      <div className="grid gap-4">
        <p className="text-sm text-muted-foreground">For CI, Playwright and agents: a token opens protected previews without signing in.</p>
        {list.error ? <Notice tone="error">{list.error.message}</Notice> : null}
        {tokens?.length === 0 ? (
          <p className="text-sm">
            <Words text={`${name} has no bypass tokens. Make one below, or with \`weft bypass create ${name}\`.`} />
          </p>
        ) : null}
        {tokens?.length ? (
          <ul aria-label="Bypass tokens" className="divide-y divide-border rounded-md border border-border">
            {tokens.map((token) => (
              <Row key={token.id} name={name} token={token} onRevoked={list.reload} />
            ))}
          </ul>
        ) : null}
        <MakeToken name={name} onMade={list.reload} />
      </div>
    </Card>
  );
}
