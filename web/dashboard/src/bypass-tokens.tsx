"use client";

// A project's bypass tokens (`weft bypass`), opened from their row on the Access tab: what opens its protected
// previews from CI, Playwright or an agent, sent in a header. A new token is shown once, as `weft bypass create` shows it, and never again; the list holds
// ids and scopes only. Revoking one cannot be undone, so it asks for the id to be typed.

import { call, type BypassMade, type BypassToken } from "@weft/sdk";
import { Button, CheckboxField, Command, Confirm, Notice, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./use-operation.ts";
import { ago, at } from "./when.ts";

const SCOPES: Record<string, string> = { previews: "Previews", "previews-and-production": "Previews and production" };

function Made({ name, made }: { name: string; made: BypassMade }) {
  const opens = made.scope === "previews" ? "previews" : "previews and production";
  return (
    <div className="grid gap-2">
      {/* The CLI's words, so both say the same. */}
      <Command
        caption={`A bypass token for ${name}'s ${opens}, shown this once: keep it in your CI's secrets. It opens them within seconds, once each server's router has it.`}
        secret
        text={made.token}
        what={`the bypass token for ${name}`}
      />
      <p className="text-xs text-muted-foreground">
        <Words text="Send it in the `x-weft-protection-bypass` header, to them alone. For a browser, send it once with `x-weft-set-bypass-cookie: true` and open pages with the cookie that comes back." />
      </p>
    </div>
  );
}

function MakeToken({
  name,
  made,
  onMade,
}: {
  name: string;
  made: BypassMade | undefined;
  onMade: (made?: BypassMade) => void;
}) {
  const [error, setError] = useState<string>();
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const production = new FormData(event.currentTarget).get("production") !== null;
    setError(undefined);
    onMade(undefined);
    try {
      onMade(await call("bypass.create", { name, ...(production ? { scope: "previews-and-production" } : {}) }));
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <form onSubmit={submit} aria-label="Make a bypass token" className="grid gap-3">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
        <CheckboxField name="production" value="yes" label="Open production too" />
        <Button
          type="submit"
          variant="primary"
          data-agent-confirm={`Whoever holds the token opens ${name}'s protected previews, and production if that is ticked.`}
        >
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

/** The tokens and a form to make one; the Access tab reads the list, so its row can say how many there are. A token
 * just made is shown until it is revoked: a token that opens nothing any more is not left on screen as if it did. */
export function BypassTokens({
  name,
  tokens,
  onChanged,
}: {
  name: string;
  tokens: readonly BypassToken[];
  onChanged: () => void;
}) {
  const [made, setMade] = useState<BypassMade>();
  const changed = (shown?: BypassMade) => {
    setMade(shown);
    if (shown) onChanged();
  };
  return (
    <div className="grid gap-4">
      {tokens.length === 0 ? (
        <p className="text-sm">
          <Words text={`${name} has no bypass tokens. Make one below, or with \`weft bypass create ${name}\`.`} />
        </p>
      ) : (
        <ul aria-label="Bypass tokens" className="divide-y divide-border rounded-md border border-border">
          {tokens.map((token) => (
            <Row
              key={token.id}
              name={name}
              token={token}
              onRevoked={() => {
                if (made?.id === token.id) setMade(undefined);
                onChanged();
              }}
            />
          ))}
        </ul>
      )}
      <MakeToken name={name} made={made} onMade={changed} />
    </div>
  );
}
