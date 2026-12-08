"use client";

// The button that puts Cloudflare in front of a project's custom domains, or takes it away, as `weft firewall
// cloudflare` does (decision 0102). On the Access tab beside the row that says how it stands, and on the Domains tab
// while a domain resolves to Cloudflare and it is off. Either way changes who reaches production on its custom
// domains within seconds, so the button carries `data-agent-confirm`: a browser agent leaves it to a person.

import { call } from "@weft/sdk";
import { Button, Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./use-operation.ts";

export function CloudflareInFront({ name, on, onChanged }: { name: string; on: boolean; onChanged: () => void }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  const consequence = on
    ? `${name}'s custom domains answer every address again, and Cloudflare's word on who each visitor is stops being believed.`
    : `${name}'s custom domains answer Cloudflare's addresses alone (403 to anyone else), and Cloudflare is believed about who each visitor is.`;
  async function change() {
    setError(undefined);
    setPending(true);
    try {
      await call("firewall.cloudflare", { name, state: on ? "off" : "on" });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }
  return (
    <>
      <Button
        size="sm"
        onClick={change}
        disabled={pending}
        focusableWhenDisabled
        data-agent-confirm={consequence}
        title={consequence}
      >
        {on ? "Take Cloudflare away" : "Put Cloudflare in front"}
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}
