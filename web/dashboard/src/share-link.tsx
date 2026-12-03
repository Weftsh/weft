"use client";

// A link that opens a branch's preview for someone without GitHub until it runs out, as `weft share` makes it
// (decision 0020). A project lets share links in only once someone turns them on; until then this says so and
// offers to, rather than leaving the API to refuse.

import { call } from "@weft/sdk";
import { Button, Card, Command, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./use-operation.ts";

const DAY_MS = 86_400_000;

/** "7 days", from when the link runs out: read a moment after it was made, so the day it was made counts. */
function lasts(expiresAt: number, now = Date.now()): string {
  const days = Math.ceil(Math.max(0, expiresAt - now) / DAY_MS);
  return days === 1 ? "1 day" : `${days} days`;
}

function TurnOn({ name, onChanged }: { name: string; onChanged: () => void }) {
  const [error, setError] = useState<string>();
  async function turnOn() {
    setError(undefined);
    try {
      await call("access.allow", { name, who: "share-links" });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <div className="grid gap-3">
      <p className="text-sm">Share links are off for {name}: nobody without GitHub can open its previews.</p>
      <div>
        <Button onClick={turnOn}>Turn share links on</Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </div>
  );
}

export function ShareLink({ name, open, onChanged }: { name: string; open: boolean; onChanged: () => void }) {
  const [error, setError] = useState<string>();
  const [link, setLink] = useState<{ url: string; expires_at: number }>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const fields = new FormData(event.currentTarget);
    const [branch, days] = ["branch", "days"].map((field) => String(fields.get(field) ?? "").trim());
    setError(undefined);
    setLink(undefined);
    setPending(true);
    try {
      setLink(await call("share.create", { name, ...(branch ? { branch } : {}), ...(days ? { days } : {}) }));
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <Card title="Share a preview">
      {open ? (
        <form onSubmit={submit} aria-label="Make a share link" className="grid gap-4">
          <div className="grid gap-3 sm:grid-cols-[2fr_1fr]">
            <TextField name="branch" label="Branch" autoComplete="off" spellCheck={false} placeholder="main" description="Whose preview it opens." />
            <TextField name="days" label="Days" autoComplete="off" inputMode="numeric" placeholder="7" description="How long it lasts, up to 30." />
          </div>
          <div>
            <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
              {pending ? "Making…" : "Make a link"}
            </Button>
          </div>
          {error ? <Notice tone="error">{error}</Notice> : null}
          {link ? (
            <div className="grid gap-2">
              <Command caption={`Anyone with this link can open the preview for ${lasts(link.expires_at)}.`} text={link.url} />
              <p className="text-xs text-muted-foreground">
                Stop every link at once by no longer letting in share links, above.
              </p>
            </div>
          ) : null}
        </form>
      ) : (
        <TurnOn name={name} onChanged={onChanged} />
      )}
    </Card>
  );
}
