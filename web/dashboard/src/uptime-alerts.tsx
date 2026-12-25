"use client";

// A project's uptime mail overrides (decision 0197): mute all uptime mail, skip recovery emails, and optionally
// override the team's downtime delay and deploy-pause, which say the team's value while they follow it
// (uptime-alert-words.ts). Each is a Settings row, as branch previews are.

import { call, type AlertSettingsView, type Project } from "@weft/sdk";
import { Button, Notice, RadioField, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./api-error.ts";
import { startsFrom } from "./current.tsx";
import { Setting } from "./setting.tsx";
import { delayState, pauseState } from "./uptime-alert-words.ts";
import { useOperation } from "./use-operation.ts";

const DELAY_PRESETS = [
  { value: "default", label: "Team default" },
  { value: "120", label: "2 minutes" },
  { value: "300", label: "5 minutes" },
  { value: "600", label: "10 minutes" },
  { value: "900", label: "15 minutes" },
  { value: "custom", label: "Custom…" },
] as const;

const PRESET_SECONDS = new Set(["120", "300", "600", "900"]);

const PAUSE_CHOICES = [
  { value: "default", label: "Team default" },
  { value: "on", label: "Pause during deploys" },
  { value: "off", label: "Do not pause" },
] as const;

function delayChoice(seconds: number | undefined): string {
  if (seconds === undefined) return "default";
  const asString = String(seconds);
  return PRESET_SECONDS.has(asString) ? asString : "custom";
}

function Mute({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const enabled = project.uptime_alerts_enabled !== false;
  const [error, setError] = useState<string>();
  async function change() {
    setError(undefined);
    try {
      await call("projects.update", {
        name: project.name,
        uptime_alerts_enabled: enabled ? "off" : "on",
      });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <>
      <Button size="sm" onClick={change} aria-label={enabled ? "Mute uptime alerts" : "Unmute uptime alerts"}>
        {enabled ? "Mute" : "Unmute"}
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}

function Recovery({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const enabled = project.uptime_recovery_alerts !== false;
  const [error, setError] = useState<string>();
  async function change() {
    setError(undefined);
    try {
      await call("projects.update", {
        name: project.name,
        uptime_recovery_alerts: enabled ? "off" : "on",
      });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <>
      <Button size="sm" onClick={change} aria-label={enabled ? "Turn off recovery emails" : "Turn on recovery emails"}>
        {enabled ? "Turn off recovery emails" : "Turn on recovery emails"}
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}

interface FormProps {
  readonly project: Project;
  /** The team's own settings, once they are known. */
  readonly team: AlertSettingsView | undefined;
  readonly onSaved: () => void;
}

const DelayForm = startsFrom("projects.get", function Delay({ project, team, onSaved }: FormProps) {
  const [choice, setChoice] = useState(delayChoice(project.downtime_alert_delay_seconds));
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [pending, setPending] = useState(false);
  const customMinutes = Math.max(1, Math.round((project.downtime_alert_delay_seconds ?? 300) / 60));

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const value =
      choice === "default"
        ? "default"
        : choice === "custom"
          ? String(Math.round(Number(String(form.get("custom_minutes") ?? "").trim()) * 60))
          : choice;
    setError(undefined);
    setSaved(undefined);
    setPending(true);
    try {
      const updated = await call("projects.update", {
        name: project.name,
        downtime_alert_delay_seconds: value,
      });
      setChoice(delayChoice(updated.downtime_alert_delay_seconds));
      setSaved(`Saved: downtime delay is ${delayState(updated.downtime_alert_delay_seconds, team).toLowerCase()}`);
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Downtime delay" className="grid gap-3">
      <RadioField
        name="downtime_delay"
        label="Downtime before mail"
        options={[...DELAY_PRESETS]}
        defaultValue={choice}
        onChange={setChoice}
      />
      {choice === "custom" ? (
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
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          aria-label={pending ? "Saving… downtime delay" : "Save downtime delay"}
        >
          {pending ? "Saving…" : "Save"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
});

const PauseForm = startsFrom("projects.get", function Pause({ project, team, onSaved }: FormProps) {
  const initial =
    project.pause_alerts_during_deploy === undefined ? "default" : project.pause_alerts_during_deploy ? "on" : "off";
  const [choice, setChoice] = useState(initial);
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError(undefined);
    setSaved(undefined);
    setPending(true);
    try {
      const updated = await call("projects.update", {
        name: project.name,
        pause_alerts_during_deploy: choice as "on" | "off" | "default",
      });
      const next =
        updated.pause_alerts_during_deploy === undefined
          ? "default"
          : updated.pause_alerts_during_deploy
            ? "on"
            : "off";
      setChoice(next);
      setSaved(`Saved: ${pauseState(updated.pause_alerts_during_deploy, team)}`);
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Pause during deploys" className="grid gap-3">
      <RadioField
        name="pause_during_deploy"
        label="During deploys"
        options={[...PAUSE_CHOICES]}
        defaultValue={choice}
        onChange={setChoice}
      />
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          aria-label={pending ? "Saving… pause during deploys" : "Save pause during deploys"}
        >
          {pending ? "Saving…" : "Save"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
});

/** Project Settings rows for uptime mail (decision 0197). */
export function UptimeAlertSettings({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const alertsOn = project.uptime_alerts_enabled !== false;
  const recoveryOn = project.uptime_recovery_alerts !== false;
  // Refused, or not answered yet: the two rows that follow the team say only that they do.
  const team = useOperation("alerts.settings.get", {}).data;
  return (
    <>
      <Setting
        label="Uptime alerts"
        state={
          <Words
            text={
              alertsOn
                ? "On: production down and back up are mailed."
                : "Off: production down and back up are not mailed."
            }
          />
        }
        action={<Mute project={project} onChanged={onChanged} />}
      />
      <Setting
        label="Recovery emails"
        state={
          <Words
            text={
              recoveryOn
                ? "On: a mailed down is followed by a back-up mail."
                : "Off: downs are mailed; recoveries are not."
            }
          />
        }
        action={<Recovery project={project} onChanged={onChanged} />}
      />
      <Setting
        label="Downtime delay"
        state={<Words text={delayState(project.downtime_alert_delay_seconds, team)} />}
        change={{ words: "Change", name: "Change the downtime delay" }}
      >
        <DelayForm project={project} team={team} onSaved={onChanged} />
      </Setting>
      <Setting
        label="Pause during deploys"
        state={<Words text={pauseState(project.pause_alerts_during_deploy, team)} />}
        change={{ words: "Change", name: "Change pause during deploys" }}
      >
        <PauseForm project={project} team={team} onSaved={onChanged} />
      </Setting>
    </>
  );
}
