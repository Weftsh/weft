"use client";

// One provisioned marketplace service: operational status, linked projects, env wiring, BYO-S3
// backup config, and restore — tailored per template rather than a bare container row.

import { call, type MarketplaceBackup, type MarketplaceService } from "@weft/sdk";
import { Badge, Button, Notice, SelectField, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./use-operation.ts";

/** Runs a change, then reloads the services list; says why when the API refuses. */
async function change(run: () => Promise<unknown>, onChanged: () => void, setError: (m?: string) => void) {
  setError(undefined);
  try {
    await run();
    onChanged();
  } catch (thrown) {
    setError(asApiError(thrown).message);
  }
}

function statusTone(status: string): "good" | "busy" | "bad" | "neutral" {
  switch (status) {
    case "running":
      return "good";
    case "provisioning":
    case "backing_up":
    case "restoring":
      return "busy";
    case "failed":
      return "bad";
    default:
      return "neutral";
  }
}

function statusLabel(status: string): string {
  switch (status) {
    case "running":
      return "Running";
    case "provisioning":
      return "Provisioning";
    case "backing_up":
      return "Backing up";
    case "restoring":
      return "Restoring";
    case "failed":
      return "Failed";
    case "stopped":
      return "Stopped";
    default:
      return status.replaceAll("_", " ");
  }
}

export function MarketplaceServiceCard({
  service,
  team,
  onChanged,
}: {
  service: MarketplaceService;
  team: readonly string[];
  onChanged: () => void;
}) {
  const [error, setError] = useState<string>();
  const [backups, setBackups] = useState<readonly MarketplaceBackup[]>();
  const unlinked = team.filter((name) => !service.projects.includes(name));
  const neon = service.template === "neon";

  async function linkProject(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const project = String(new FormData(event.currentTarget).get("project") ?? "");
    await change(() => call("marketplace.link", { service: service.name, project }), onChanged, setError);
  }

  async function saveBackup(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    await change(
      () =>
        call("marketplace.backup_config", {
          service: service.name,
          endpoint: String(form.get("endpoint") ?? ""),
          region: String(form.get("region") ?? ""),
          bucket: String(form.get("bucket") ?? ""),
          access_key: String(form.get("access_key") ?? ""),
          secret: String(form.get("secret") ?? ""),
          prefix: String(form.get("prefix") ?? "") || undefined,
          schedule: String(form.get("schedule") ?? "") || undefined,
        }),
      onChanged,
      setError,
    );
  }

  async function loadBackups() {
    setError(undefined);
    try {
      setBackups(await call("marketplace.backups", { service: service.name }));
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }

  return (
    <section aria-label={service.name} className="grid gap-4 rounded-lg border border-border bg-card p-4 sm:p-5">
      <div className="grid gap-2">
        <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
          <h2 className="text-lg font-semibold tracking-tight">{service.name}</h2>
          <Badge tone={statusTone(service.status)}>{statusLabel(service.status)}</Badge>
          {neon ? <Badge tone="accent">Self-Hosted Neon</Badge> : null}
        </div>
        <p className="text-sm text-muted-foreground">
          Template <span className="font-mono text-foreground">{service.template}</span>
          {service.server ? ` · server ${service.server}` : " · not placed on a server yet"}
          {service.port != null ? ` · port ${service.port}` : ""}
        </p>
        <p className="text-sm">
          Env wiring:{" "}
          {service.projects.length === 0 ? (
            <span className="text-muted-foreground">no projects linked</span>
          ) : (
            <span className="font-medium">{service.projects.join(", ")}</span>
          )}
          {neon ? (
            <span className="text-muted-foreground">
              {" "}
              · injects <span className="font-mono">DATABASE_URL</span>
            </span>
          ) : null}
        </p>
        <p className="text-xs text-muted-foreground">
          Storage: {service.has_backup_config ? "BYO-S3 backup configured" : "BYO-S3 backup not configured yet"}
        </p>
        {service.detail ? <p className="text-xs text-muted-foreground">{service.detail}</p> : null}
      </div>

      {unlinked.length > 0 ? (
        <form
          onSubmit={linkProject}
          aria-label={`Link a project to ${service.name}`}
          className="flex flex-wrap items-end gap-3"
        >
          <div className="min-w-0 flex-1 sm:max-w-xs">
            <SelectField
              name="project"
              label="Project"
              required
              placeholder="Pick one"
              options={unlinked.map((name) => ({ value: name, label: name }))}
            />
          </div>
          <Button
            type="submit"
            variant="secondary"
            data-agent-confirm={`The project's variables get ${service.name}'s address and password.`}
          >
            Link & wire env
          </Button>
        </form>
      ) : null}

      <form
        onSubmit={saveBackup}
        aria-label={`BYO-S3 backup for ${service.name}`}
        className="grid gap-3 sm:grid-cols-2"
      >
        <TextField name="endpoint" label="S3 endpoint" required autoComplete="off" spellCheck={false} />
        <TextField name="region" label="Region" required autoComplete="off" spellCheck={false} />
        <TextField name="bucket" label="Bucket" required autoComplete="off" spellCheck={false} />
        <TextField name="prefix" label="Prefix" autoComplete="off" spellCheck={false} />
        <TextField name="access_key" label="Access key" required autoComplete="off" spellCheck={false} />
        <TextField name="secret" label="Secret" required secret spellCheck={false} />
        <TextField name="schedule" label="Schedule (cron)" autoComplete="off" spellCheck={false} />
        <div className="flex flex-wrap items-end gap-2">
          <Button
            type="submit"
            variant="secondary"
            data-agent-confirm={`${service.name}'s backups, all it holds, are kept in the bucket.`}
          >
            Save backup config
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={!service.has_backup_config}
            onClick={() =>
              void change(() => call("marketplace.backup", { service: service.name }), onChanged, setError)
            }
          >
            Back up now
          </Button>
          <Button type="button" variant="ghost" onClick={() => void loadBackups()}>
            List backups
          </Button>
        </div>
      </form>

      {backups ? (
        <ul aria-label={`Backups of ${service.name}`} className="grid gap-2 text-sm">
          {backups.length === 0 ? <li className="text-muted-foreground">No backups yet.</li> : null}
          {backups.map((backup) => (
            <li key={backup.id} className="flex flex-wrap items-center gap-2">
              <span>
                {backup.id} · {backup.status}
              </span>
              {backup.status === "complete" ? (
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-agent-confirm={`Replaces what ${service.name} holds with the backup.`}
                  onClick={() =>
                    void change(
                      () => call("marketplace.restore", { service: service.name, backup: backup.id }),
                      onChanged,
                      setError,
                    )
                  }
                >
                  Restore
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}

      <div>
        <Button
          type="button"
          variant="danger"
          data-agent-confirm={`Deletes ${service.name}, which projects may be using.`}
          onClick={() => void change(() => call("marketplace.delete", { service: service.name }), onChanged, setError)}
        >
          Delete
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </section>
  );
}
