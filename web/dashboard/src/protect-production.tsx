"use client";

// Whether production asks for sign-in too, as `weft access protect-production` sets it. Either way changes who can
// see the live site at once, so the button carries `data-agent-confirm`: a browser agent leaves it to a person.

import { call } from "@weft/sdk";
import { Button, Card, Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./use-operation.ts";

export function ProtectProduction({
  name,
  protect,
  onChanged,
}: {
  name: string;
  protect: boolean;
  onChanged: () => void;
}) {
  const [error, setError] = useState<string>();
  const consequence = protect
    ? `Makes ${name}'s production public again: anyone can open it, signed in or not.`
    : `Asks everyone who opens ${name}'s production to sign in with GitHub, and lets in only those its previews let in.`;
  async function change() {
    setError(undefined);
    try {
      await call("access.protect_production", { name, protect: protect ? "off" : "on" });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <Card title="Production">
      <div className="grid gap-3">
        {/* The CLI's words, so both say the same. */}
        <p className="text-sm">
          {protect ? "Production asks for sign-in too, and lets in the same people." : "Production is public."}
        </p>
        <p className="text-sm text-muted-foreground">{consequence}</p>
        <div>
          <Button onClick={change} data-agent-confirm={consequence}>
            {protect ? "Make production public" : "Ask for sign-in on production"}
          </Button>
        </div>
        {error ? <Notice tone="error">{error}</Notice> : null}
      </div>
    </Card>
  );
}
