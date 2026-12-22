"use client";

// One marketplace service card: link a project, configure BYO-S3 backup, trigger backup/restore, delete.

import { call, type MarketplaceBackup, type MarketplaceService } from "@weft/sdk";
import { Button, Notice, SelectField, TextField } from "@weft/ui";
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
    <section aria-label={service.name} className="grid gap-4 rounded-lg border border-border bg-card p-4">
      <div className="grid gap-1">
        <h2 className="text-lg font-semibold tracking-tight">{service.name}</h2>
        <p className="text-sm text-muted-foreground">
          {service.template} · {service.status}
          {service.has_backup_config ? " · BYO-S3 configured" : ""}
        </p>
        <p className="text-sm">Projects: {service.projects.length === 0 ? "none" : service.projects.join(", ")}</p>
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
