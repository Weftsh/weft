"use client";

// A link that opens a branch's preview for someone without GitHub until it runs out, as `weft share` makes it
// (decision 0020). A project lets share links in only once someone turns them on, so the Access tab offers to until
// then, rather than leaving the API to refuse; once on, the form makes a link, and turning them off stops every one.

import { call, type ShareLinkMade } from "@weft/sdk";
import { Button, Command, Confirm, Notice, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { lasting } from "./access-words.ts";
import { Advanced } from "./advanced.tsx";
import { asApiError } from "./use-operation.ts";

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
      <Button
        size="sm"
        onClick={turn(true)}
        data-agent-confirm={`${name}'s previews can then be opened by anyone sent a link to one.`}
      >
        Turn share links on
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}

/** The form that makes a link, and the link it made, `made`, which the list beside it takes away once revoked. */
export function ShareLink({
  name,
  branch,
  made: link,
  onMade: setLink,
  onChanged,
}: {
  name: string;
  branch: string;
  made: ShareLinkMade | undefined;
  onMade: (made?: ShareLinkMade) => void;
  onChanged: () => void;
}) {
  const off = useShareLinks(name, onChanged);
  const [error, setError] = useState<string>();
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
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm="Anyone with the link opens the preview, with no sign-in, until it runs out."
          >
            {pending ? "Making…" : "Make a link"}
          </Button>
        </div>
        {error ? <Notice tone="error">{error}</Notice> : null}
        {link ? (
          <Command
            caption={`Anyone with this link can open the preview for ${lasting(link.expires_at)}.`}
            secret
            text={link.url}
            what="the share link"
          />
        ) : null}
      </form>
      <p className="flex flex-wrap items-center gap-x-2 gap-y-2 text-sm text-muted-foreground">
        Every link stops at once when share links are off.
        <Confirm
          verb="Turn share links off"
          subject="share-links"
          name="Turn share links off"
          title="Turn share links off?"
          consequence={`Every share link for ${name} stops working at once. New links cannot be made until share links are turned on again.`}
          confirmLabel="Turn share links off"
          triggerVariant="danger"
          action={off.turn(false)}
        />
      </p>
      {off.error ? <Notice tone="error">{off.error}</Notice> : null}
    </div>
  );
}
