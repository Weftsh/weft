"use client";

// The team's tokens, as `weft tokens list` shows them: whose each is, what it reaches and when it stops, never the
// token. Revoking one asks for its id to be typed; whatever uses it is refused from its next request. A token for
// an agent is made in the terminal, with the command the form above the list writes, so nothing here is told of it: the
// list is read again every few seconds, and shows a token just made without reloading the page.

import { call, type Token } from "@weft/sdk";
import { Card, Confirm, Notice } from "@weft/ui";
import { useEffect, useState } from "react";

import { MakeToken } from "./make-token.tsx";
import { Reveal } from "./reveal.tsx";
import { reaches, stops } from "./token-words.ts";
import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

const EVERY_MS = 5000;

function Row({ token, onRevoked }: { token: Token; onRevoked: (said: string) => void }) {
  // A client's name is its own claim, so it is shown quoted.
  const name = token.name ?? (token.client ? `“${token.client}” (MCP client)` : "(weft login)");
  const revoke = async () => {
    const answer = await call("tokens.revoke", { id: token.id });
    onRevoked(
      answer.revoked
        ? `Revoked ${answer.id}: it stops on its next request.`
        : `There is no token ${answer.id}: nothing changed.`,
    );
  };
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
      <div className="min-w-0">
        <p className="text-sm font-medium">
          {name} <span className="break-all font-mono text-xs font-normal text-muted-foreground">{token.id}</span>
        </p>
        <p className="text-xs text-muted-foreground">
          Reaches {reaches(token)}, {stops(token)} · {token.owner ?? "the operator"}&apos;s, made{" "}
          <span title={at(token.created_at)}>{ago(token.created_at)}</span>
        </p>
      </div>
      <Confirm
        verb="Revoke"
        subject={token.id}
        title={`Revoke ${name}?`}
        consequence={`Whatever uses ${token.id} is refused from its next request. This cannot be undone.`}
        action={revoke}
      />
    </li>
  );
}

export function Tokens() {
  const list = useOperation("tokens.list", {});
  const { reload } = list;
  useEffect(() => {
    const timer = setInterval(reload, EVERY_MS);
    return () => clearInterval(timer);
  }, [reload]);
  const [said, setSaid] = useState<string>();
  const tokens = list.data;
  const revoked = (words: string) => {
    setSaid(words);
    reload();
  };
  return (
    <section aria-labelledby="tokens-heading" className="grid gap-3">
      <Reveal
        heading={
          <h2 id="tokens-heading" className="text-base font-semibold">
            Tokens
          </h2>
        }
        action="New token"
        openAtFirst={tokens?.length === 0}
      >
        <Card>
          <p className="mb-4 text-sm text-muted-foreground">
            For an agent: it reaches one project, for some days, and nothing else of the team&apos;s. An agent with it
            cannot add members, make tokens or touch another project. Name it and pick its project for the command that
            makes one.
          </p>
          <MakeToken />
        </Card>
      </Reveal>
      {list.error ? <Notice tone="error">{list.error.message}</Notice> : null}
      {said ? <Notice>{said}</Notice> : null}
      {!list.data && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading tokens…
        </p>
      ) : null}
      {tokens?.length === 0 ? <p className="text-sm text-muted-foreground">No tokens yet.</p> : null}
      {tokens?.length ? (
        <ul aria-label="Tokens" className="divide-y divide-border rounded-lg border border-border bg-card">
          {tokens.map((token) => (
            <Row key={token.id} token={token} onRevoked={revoked} />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
