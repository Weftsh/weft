"use client";

// The person's referral link and the credit it has earned (decision 0198).

import { call, type ReferralView } from "@weft/sdk";
import { Button, Card, Notice } from "@weft/ui";
import { useState } from "react";

import { money } from "./cloud-words.ts";
import { NotRead } from "./old-answer.tsx";
import { useOperation, type Read } from "./use-operation.ts";

function LinkCard({ view }: { view: ReferralView }) {
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string>();
  const copy = async () => {
    setError(undefined);
    try {
      await navigator.clipboard.writeText(view.link);
      setCopied(true);
      // Analytics only: a failed beacon must not undo the copy or show as an error.
      void call("referrals.copied", {}).catch(() => undefined);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      setError("Could not copy the link. Select it and copy it yourself.");
    }
  };
  return (
    <Card>
      <div className="grid gap-3">
        <div className="grid gap-1">
          <h2 id="referrals-heading" className="text-base font-semibold">
            Your referral link
          </h2>
          <p className="text-sm text-muted-foreground">
            Share this link. When someone signs up and pays for their first month, you get what they paid as credit on
            your plan, up to one free month.
          </p>
        </div>
        <p className="break-all rounded-md border border-border bg-muted/40 px-3 py-2 font-mono text-sm">{view.link}</p>
        <div className="flex flex-wrap items-center gap-3">
          <Button type="button" onClick={() => void copy()}>
            {copied ? "Copied" : "Copy link"}
          </Button>
          {error ? <Notice tone="error">{error}</Notice> : null}
        </div>
      </div>
    </Card>
  );
}

function Counts({ view }: { view: ReferralView }) {
  return (
    <ul className="grid gap-3 sm:grid-cols-3">
      {[
        { label: "Signed up", value: view.signed_up },
        { label: "Paid", value: view.converted },
        { label: "Credit earned", value: money(view.earned_cents, "USD") },
      ].map((row) => (
        <li key={row.label} className="grid gap-1 rounded-md border border-border px-3 py-3">
          <span className="text-sm text-muted-foreground">{row.label}</span>
          <span className="text-2xl font-semibold tabular-nums">{row.value}</span>
        </li>
      ))}
    </ul>
  );
}

function Body({ read }: { read: Read<ReferralView> }) {
  if (read.error) return <NotRead read={read} what="the referrals" />;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading referrals…
      </p>
    );
  }
  return (
    <div className="grid gap-4">
      <LinkCard view={read.data} />
      <Counts view={read.data} />
    </div>
  );
}

export function Referrals() {
  const read = useOperation("referrals.show", {});
  return (
    <section aria-labelledby="referrals-heading" className="grid gap-3">
      <Body read={read} />
    </section>
  );
}
