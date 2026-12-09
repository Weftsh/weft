"use client";

// A link that opens a branch's preview for someone without GitHub until it runs out, as `weft share` makes it
// (decision 0020). A project lets share links in only once someone turns them on, so the Access tab offers to until
// then, rather than leaving the API to refuse; once on, the form makes a link, and turning them off stops every one.

import { call } from "@weft/sdk";
import { Button, Command, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { Advanced } from "./advanced.tsx";
import { asApiError } from "./use-operation.ts";

const DAY_MS = 86_400_000;

/** "7 days", from when the link runs out: read a moment after it was made, so the day it was made counts. */
function lasts(expiresAt: number, now = Date.now()): string {
  const days = Math.ceil(Math.max(0, expiresAt - now) / DAY_MS);
  return days === 1 ? "1 day" : `${days} days`;
}

/** Lets share links in, or out again: `access.allow` or `access.deny` of `share-links`. */
function useShareLinks(name: string, onChanged: () => void) {
  const [error, setError] = useState<string>();
  const turn = (on: boolean) => async () => {
    setError(undefined);
    try {
      await call(on ? "access.allow" : "access.deny", { name, who: "share-links" });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  };
  return { error, turn };
}

export function TurnOnShareLinks({ name, onChanged }: { name: string; onChanged: () => void }) {
  const { error, turn } = useShareLinks(name, onChanged);
  return (
    <>
      <Button size="sm" onClick={turn(true)}>
        Turn share links on
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}

export function ShareLink({ name, branch, onChanged }: { name: string; branch: string; onChanged: () => void }) {
  const off = useShareLinks(name, onChanged);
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
    <div className="grid gap-4">
      <form onSubmit={submit} aria-label="Make a share link" className="grid gap-4">
        <TextField
          name="branch"
          label="Branch"
          autoComplete="off"
          spellCheck={false}
          placeholder={branch}
          description="Whose preview it opens."
        />
        <Advanced defaults="it lasts 7 days">
          <TextField
            name="days"
            label="Days"
            autoComplete="off"
            inputMode="numeric"
            placeholder="7"
            description="How long it lasts, up to 30."
          />
        </Advanced>
        <div>
          <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
            {pending ? "Making…" : "Make a link"}
          </Button>
        </div>
        {error ? <Notice tone="error">{error}</Notice> : null}
        {link ? (
          <Command
            caption={`Anyone with this link can open the preview for ${lasts(link.expires_at)}.`}
            text={link.url}
            what="the share link"
          />
        ) : null}
      </form>
      <p className="flex flex-wrap items-center gap-x-2 text-sm text-muted-foreground">
        Every link stops at once when share links are off.
        <Button variant="link" onClick={off.turn(false)}>
          Turn share links off
        </Button>
      </p>
      {off.error ? <Notice tone="error">{off.error}</Notice> : null}
    </div>
  );
}
