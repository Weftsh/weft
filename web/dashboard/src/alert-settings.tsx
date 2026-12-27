"use client";

// Team defaults for production uptime mail (decision 0197): how long downtime waits before a mail, and whether
// deploys pause those mails. Lives on the Alerts tab below the address list; projects may override each.

import { call, type AlertSettingsView } from "@weft/sdk";
import { Button, CheckboxField, Notice, RadioField, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./api-error.ts";
import { startsFrom } from "./current.tsx";
import { NotRead } from "./old-answer.tsx";
import { useOperation } from "./use-operation.ts";

const PRESETS = [
  { value: "120", label: "2 minutes" },
  { value: "300", label: "5 minutes" },
  { value: "600", label: "10 minutes" },
  { value: "900", label: "15 minutes" },
  { value: "custom", label: "Custom…" },
] as const;

const PRESET_SECONDS = new Set(["120", "300", "600", "900"]);

function chosen(seconds: number): string {
  const asString = String(seconds);
  return PRESET_SECONDS.has(asString) ? asString : "custom";
}

function delayWords(seconds: number): string {
  if (seconds % 60 === 0) {
    const minutes = seconds / 60;
    return minutes === 1 ? "1 minute" : `${minutes} minutes`;
  }
  return `${seconds} seconds`;
}

function standing(settings: AlertSettingsView): string {
  const delay = delayWords(settings.downtime_alert_delay_seconds);
  return settings.pause_alerts_during_deploy
    ? `Production-down mail waits ${delay} of downtime; deploys pause those mails.`
    : `Production-down mail waits ${delay} of downtime; deploys do not pause those mails.`;
}

function savedWords(settings: AlertSettingsView): string {
  const now = standing(settings);
  return `Saved: ${now.charAt(0).toLowerCase()}${now.slice(1)}`;
}

function DefaultsForm({
  settings,
  onSaved,
}: {
  settings: AlertSettingsView;
  onSaved: (next: AlertSettingsView) => void;
}) {
  const [delay, setDelay] = useState(chosen(settings.downtime_alert_delay_seconds));
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  const customMinutes = Math.max(1, Math.round(settings.downtime_alert_delay_seconds / 60));

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const seconds =
      delay === "custom" ? String(Math.round(Number(String(form.get("custom_minutes") ?? "").trim()) * 60)) : delay;
    const pause = form.get("pause_during_deploy") === "on" ? "on" : "off";
    setError(undefined);
    setPending(true);
    try {
      const next = await call("alerts.settings.update", {
        downtime_alert_delay_seconds: seconds,
        pause_alerts_during_deploy: pause,
      });
      setDelay(chosen(next.downtime_alert_delay_seconds));
      onSaved(next);
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Uptime alert defaults" className="grid gap-4">
      <RadioField
        name="downtime_delay"
        label="Downtime before mail"
        options={[...PRESETS]}
        defaultValue={delay}
        onChange={setDelay}
      />
      {delay === "custom" ? (
        <TextField
          name="custom_minutes"
          label="Custom minutes"
          defaultValue={String(customMinutes)}
          inputMode="numeric"
          pattern="[0-9]+"
          required
          hint="Whole minutes from 1 to 60."
          autoComplete="off"
          className="w-48"
        />
      ) : null}
      <CheckboxField
        name="pause_during_deploy"
        value="on"
        label="Pause alerts during deploys and promotions"
        defaultChecked={settings.pause_alerts_during_deploy}
      />
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          aria-label={pending ? "Saving… uptime alert defaults" : "Save uptime alert defaults"}
        >
          {pending ? "Saving…" : "Save"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}

const Form = startsFrom("alerts.settings.get", DefaultsForm);

/** Team uptime mail defaults for the Alerts tab (wire below the address list). */
export function AlertSettings() {
  // Its form waits for this page's own answer, and draws none from before.
  const list = useOperation("alerts.settings.get", {}, undefined, { drawn: false });
  const [saved, setSaved] = useState<string>();
  const onSaved = (next: AlertSettingsView) => {
    setSaved(savedWords(next));
    list.reload();
  };
  return (
    <section aria-labelledby="uptime-alert-defaults-heading" className="grid gap-3">
      <div className="grid gap-1">
        <h2 id="uptime-alert-defaults-heading" className="text-base font-semibold">
          Uptime mail
        </h2>
        <p className="text-sm text-muted-foreground">
          Sent when production has been down for a while, and when it is back up. A project&apos;s Settings can say
          otherwise.
        </p>
      </div>
      <NotRead read={list} what="the uptime mail defaults" />
      {!list.data && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading uptime mail defaults…
        </p>
      ) : null}
      {list.data ? (
        <Form
          key={`${list.data.downtime_alert_delay_seconds}-${list.data.pause_alerts_during_deploy}`}
          settings={list.data}
          onSaved={onSaved}
        />
      ) : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </section>
  );
}
