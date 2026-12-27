"use client";

// The team's plan, on a control plane that bills (decision 0087), as `weft billing` shows it: where it stands, what
// it counts and when it renews, and the one thing to do next, at Stripe: pay at its Checkout page while the plan is
// off, or change the card, read invoices or cancel in its portal while it is on. Stripe's signed word puts a plan on,
// never this page: a person Stripe sends back from paying (`?paid`) has the control plane ask Stripe at once, which
// finds the session paid even before its event arrives.

import { call, type BillingView } from "@weft/sdk";
import { Button, Card, Notice, TextField } from "@weft/ui";
import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";

import { asApiError } from "./api-error.ts";
import { teamHref } from "./links.ts";
import { NotRead } from "./old-answer.tsx";
import { details, headline, next } from "./plan-words.ts";
import { useAsked } from "./use-asked.ts";
import { useOperation, type Read } from "./use-operation.ts";

const ACTIONS = {
  checkout: { id: "billing.checkout", label: "Add a card", note: undefined },
  portal: {
    id: "billing.portal",
    label: "Manage at Stripe",
    note: "Change the card, read invoices or cancel there.",
  },
} as const;

/** Back from paying, asks Stripe once whether the plan is on, then reads it again: whether it was still not. */
function useAskedOnReturn(read: Read<BillingView>): boolean {
  const { paid } = useAsked();
  const router = useRouter();
  const asked = useRef(false);
  const [notYet, setNotYet] = useState(false);
  const view = read.data;
  const { reload } = read;
  useEffect(() => {
    if (!paid || !view || asked.current) return;
    asked.current = true;
    router.replace(teamHref("plan"));
    if (next(view) === "portal") return;
    // An answer that is not "on" (a link, a refusal) leaves the read below to say where the plan stands.
    call("billing.checkout", {})
      .then(
        (link) => setNotYet(!link.on),
        () => setNotYet(true),
      )
      .finally(reload);
  }, [paid, view, router, reload]);
  return notYet && view !== undefined && next(view) === "checkout";
}

export function Plan() {
  const read = useOperation("billing.show", {});
  const notYet = useAskedOnReturn(read);
  const [error, setError] = useState<string>();
  const [going, setGoing] = useState(false);
  const view = read.data;
  if (read.error) return <NotRead read={read} what="the plan" />;
  if (!view) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading the plan…
      </p>
    );
  }
  const action = ACTIONS[next(view)];
  const go = async (promoCode?: string) => {
    setGoing(true);
    setError(undefined);
    try {
      const link =
        action.id === "billing.checkout"
          ? await call("billing.checkout", promoCode ? { promo_code: promoCode } : {})
          : await call("billing.portal", {});
      // Off to Stripe; a checkout already paid has no link, and the plan reads as on.
      if (link.url) window.location.assign(link.url);
      else {
        setGoing(false);
        read.reload();
      }
    } catch (thrown) {
      setError(asApiError(thrown).message);
      setGoing(false);
    }
  };
  return (
    <section aria-labelledby="plan-heading" className="grid gap-3">
      <Card>
        <div className="grid gap-4 sm:flex sm:items-center sm:justify-between">
          <div className="grid min-w-0 gap-1">
            <h2 id="plan-heading" className="text-base font-semibold">
              {headline(view.says)}
            </h2>
            <p className="text-sm text-muted-foreground">{details(view)}</p>
            {action.note ? <p className="text-sm text-muted-foreground">{action.note}</p> : null}
          </div>
          {action.id === "billing.checkout" ? (
            <form
              className="grid gap-3 sm:flex sm:shrink-0 sm:items-end"
              onSubmit={(event) => {
                event.preventDefault();
                const raw = new FormData(event.currentTarget).get("promo_code");
                const code = typeof raw === "string" ? raw.trim() : "";
                void go(code || undefined);
              }}
            >
              <TextField
                name="promo_code"
                label="Promo code"
                placeholder="Optional"
                autoComplete="off"
                spellCheck={false}
                className="w-full sm:w-44"
                onEdit={() => setError(undefined)}
              />
              <Button
                type="submit"
                variant="primary"
                className="justify-self-start sm:shrink-0"
                disabled={going}
                focusableWhenDisabled
              >
                {going ? "Opening Stripe…" : action.label}
              </Button>
            </form>
          ) : (
            <Button
              variant={view.standing === "past_due" ? "primary" : "secondary"}
              className="justify-self-start sm:shrink-0"
              onClick={() => void go()}
              disabled={going}
              focusableWhenDisabled
            >
              {going ? "Opening Stripe…" : action.label}
            </Button>
          )}
        </div>
      </Card>
      {notYet ? (
        <Notice>Stripe has not said the payment went through yet. Open this tab again in a minute.</Notice>
      ) : null}
      {error ? <Notice tone="error">{error}</Notice> : null}
    </section>
  );
}
