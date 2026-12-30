"use client";

// One of the team's marketplace services, as `weft marketplace` drives it (decision 0214): where it stands, each project
// linked to it with a button that unlinks it, a form that links another, where its backups go, the backups it can be
// restored from, and deleting it. What reaches an app's variables or the service's data carries `data-agent-confirm`, so
// a browser agent leaves it to a person; restoring and deleting ask for the service's name first.

import { call, type Inputs, type MarketplaceBackup, type MarketplaceService } from "@weft/sdk";
import { Button, Confirm, cx, Notice, SelectField, TextField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./api-error.ts";
import { startsFrom } from "./current.tsx";
import { projectHref } from "./links.ts";
import {
  afterRewiring,
  backedUpTo,
  backedUpWhen,
  deleting,
  restoring,
  standing,
  unlinking,
} from "./marketplace-words.ts";
import { NotRead } from "./old-answer.tsx";
import { Setting } from "./setting.tsx";
import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

/** Runs a change, then has the page read the services again: what it did, in the words `work` gives, or why not. */
function useChange(onChanged: () => void) {
  const [error, setError] = useState<string>();
  const [done, setDone] = useState<string>();
  const [pending, setPending] = useState(false);
  async function change(work: () => Promise<string | undefined>) {
    setError(undefined);
    setDone(undefined);
    setPending(true);
    try {
      setDone(await work());
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }
  const said = (
    <>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {done ? <Notice>{done}</Notice> : null}
    </>
  );
  return { said, pending, change };
}

function Links({
  service,
  team,
  onChanged,
}: {
  service: MarketplaceService;
  team: readonly string[];
  onChanged: () => void;
}) {
  const { said, pending, change } = useChange(onChanged);
  const left = team.filter((name) => !service.projects.includes(name));
  if (team.length === 0 && service.projects.length === 0) return null;
  function link(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const project = String(form.get("project") ?? "");
    const environment = String(form.get("environment") ?? "production");
    void change(async () =>
      afterRewiring(await call("marketplace.link", { service: service.name, project, environment }), "Linked"),
    );
  }
  const linked = service.projects.length ? (
    <ul aria-label={`Projects linked to ${service.name}`} className="grid gap-1">
      {service.projects.map((project) => (
        <li key={project} className="flex flex-wrap items-center gap-x-3">
          <a
            href={projectHref(project, "variables")}
            className="min-w-6 truncate py-0.5 font-mono text-foreground underline-offset-4 hover:underline"
          >
            {project}
          </a>
          <Button
            size="sm"
            variant="ghost"
            disabled={pending}
            aria-label={`Unlink ${project} from ${service.name}`}
            data-agent-confirm={unlinking(service, project)}
            onClick={() =>
              change(async () =>
                afterRewiring(await call("marketplace.unlink", { service: service.name, project }), "Unlinked"),
              )
            }
          >
            Unlink
          </Button>
        </li>
      ))}
    </ul>
  ) : (
    "None linked"
  );
  const state = (
    <div className="grid gap-2">
      {linked}
      {said}
    </div>
  );
  if (left.length === 0) return <Setting label="Projects" state={state} />;
  return (
    <Setting
      label="Projects"
      state={state}
      change={{ words: "Link a project", name: `Link a project to ${service.name}` }}
    >
      {/* Keyed by what is linked, so once a project is the form starts again at "Pick one", not at the next. */}
      <form
        key={service.projects.join(" ")}
        onSubmit={link}
        aria-label={`Link a project to ${service.name}`}
        className="flex flex-wrap items-end gap-3"
      >
        <div className="min-w-0 flex-1 sm:max-w-xs">
          <SelectField
            name="project"
            label="Project"
            required
            placeholder="Pick one"
            options={left.map((name) => ({ value: name, label: name }))}
          />
        </div>
        <div className="min-w-0 flex-1 sm:max-w-xs">
          <SelectField
            name="environment"
            label="Environment"
            defaultValue="production"
            options={[
              { value: "production", label: "Production" },
              { value: "preview", label: "Previews" },
              { value: "both", label: "Both: previews share production's data" },
            ]}
          />
        </div>
        <Button
          type="submit"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm={`The project gets ${service.name}'s variables, and is deployed again with them.`}
        >
          Link
        </Button>
      </form>
    </Setting>
  );
}

const text = (form: FormData, name: string) => String(form.get(name) ?? "");

// The schedule it has stands in the form, and is written back with whatever bucket is chosen.
const BackupForms = startsFrom(
  "marketplace.list",
  function Forms({
    service,
    pending,
    save,
  }: {
    service: MarketplaceService;
    pending: boolean;
    save: (to: Omit<Inputs["marketplace.backup_config"], "service">) => void;
  }) {
    const storage = useOperation("storage.show", {});
    // Neither form before it is known whether there are two: the second would move down as the first came.
    if (!storage.data && !storage.error) {
      return (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading the team&apos;s bucket…
        </p>
      );
    }
    const teams = storage.data?.bucket?.bucket;
    function submit(event: FormEvent<HTMLFormElement>, own: boolean) {
      event.preventDefault();
      const form = new FormData(event.currentTarget);
      const schedule = text(form, "schedule") || undefined;
      if (own) return save({ own_bucket: true, schedule });
      save({
        endpoint: text(form, "endpoint"),
        region: text(form, "region"),
        bucket: text(form, "bucket"),
        access_key: text(form, "access_key"),
        secret: text(form, "secret"),
        prefix: text(form, "prefix") || undefined,
        schedule,
      });
    }
    const copied = `Everything ${service.name} holds is copied to this bucket with each backup.`;
    const kept = service.backup_schedule ?? "";
    const schedule = (label: string) => (
      <TextField
        key={kept}
        name="schedule"
        label={label}
        defaultValue={kept}
        description="Left empty, it is backed up only when asked."
        autoComplete="off"
        spellCheck={false}
      />
    );
    return (
      <div className="grid gap-5">
        {storage.error ? <NotRead read={storage} what="the team's bucket" /> : null}
        {teams ? (
          <form
            onSubmit={(event) => submit(event, true)}
            aria-label={`Back up ${service.name} to the team's bucket`}
            className="grid gap-3 sm:grid-cols-2"
          >
            <p className="text-sm text-muted-foreground sm:col-span-2">
              <span className="font-mono text-foreground">{teams}</span>, with the key the team has for it. Whoever can
              read that bucket can read these backups.
            </p>
            {schedule("Schedule (cron)")}
            <div className="flex items-end">
              <Button type="submit" disabled={pending} focusableWhenDisabled data-agent-confirm={copied}>
                Use the team&apos;s bucket
              </Button>
            </div>
          </form>
        ) : null}
        <form
          onSubmit={(event) => submit(event, false)}
          aria-label={`Where ${service.name} is backed up`}
          className={cx("grid gap-3 sm:grid-cols-2", teams && "border-t border-border pt-4")}
        >
          {teams ? <p className="text-sm font-medium sm:col-span-2">Or another bucket</p> : null}
          <TextField name="endpoint" label="S3 endpoint" required autoComplete="off" spellCheck={false} />
          <TextField name="region" label="Region" required autoComplete="off" spellCheck={false} />
          <TextField name="bucket" label="Bucket" required autoComplete="off" spellCheck={false} />
          <TextField name="prefix" label="Prefix" autoComplete="off" spellCheck={false} />
          <TextField name="access_key" label="Access key" required autoComplete="off" spellCheck={false} />
          <TextField name="secret" label="Secret" required secret spellCheck={false} />
          {schedule(teams ? "Its schedule (cron)" : "Schedule (cron)")}
          <div className="flex items-end">
            <Button type="submit" disabled={pending} focusableWhenDisabled data-agent-confirm={copied}>
              Save
            </Button>
          </div>
        </form>
      </div>
    );
  },
);

function BackupBucket({ service, onChanged }: { service: MarketplaceService; onChanged: () => void }) {
  const { said, pending, change } = useChange(onChanged);
  const words = service.has_backup_config ? "Change bucket" : "Choose a bucket";
  return (
    <Setting
      label="Backup bucket"
      state={
        <div className="grid gap-2">
          <p className={service.bucket_changed ? "font-medium text-danger" : undefined}>{backedUpTo(service)}</p>
          {service.has_backup_config && !service.bucket_changed ? <p>{backedUpWhen(service)}</p> : null}
          {said}
        </div>
      }
      change={{ words, name: `${words} for ${service.name}` }}
    >
      <BackupForms
        service={service}
        pending={pending}
        save={(to) =>
          void change(async () => {
            const kept = await call("marketplace.backup_config", { service: service.name, ...to });
            return `Backups of ${service.name} go to ${kept.backup_bucket ?? "that bucket"}.`;
          })
        }
      />
    </Setting>
  );
}

function Backups({ service, onChanged }: { service: MarketplaceService; onChanged: () => void }) {
  const [backups, setBackups] = useState<readonly MarketplaceBackup[]>();
  const { said, pending, change } = useChange(onChanged);
  const read = async () => setBackups(await call("marketplace.backups", { service: service.name }));
  return (
    <Setting
      label="Backups"
      state={
        <div className="grid gap-2">
          {backups ? (
            <ul aria-label={`Backups for ${service.name}`} className="grid gap-2">
              {backups.length === 0 ? <li>None yet</li> : null}
              {backups.map((backup) => (
                <li key={backup.id} className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  <span>
                    <span title={at(backup.created_at)}>{ago(backup.created_at)}</span>, {backup.status}
                    {backup.service_name === service.name ? "" : `, of ${backup.service_name}, deleted since`}
                    {backup.detail ? `: ${backup.detail}` : ""}
                  </span>
                  {backup.status === "complete" ? (
                    <Confirm
                      verb="Restore"
                      subject={service.name}
                      name={`Restore ${service.name} from ${backup.id}`}
                      title={`Restore ${service.name}?`}
                      consequence={restoring(service, backup)}
                      action={async () => {
                        await call("marketplace.restore", { service: service.name, backup: backup.id });
                        onChanged();
                      }}
                    />
                  ) : null}
                </li>
              ))}
            </ul>
          ) : null}
          {/* Stays once the list shows: a backup just asked for is "pending" until it is read again. */}
          <Button
            size="sm"
            variant="ghost"
            className="-ml-3 justify-self-start"
            disabled={pending}
            onClick={() => change(async () => void (await read()))}
          >
            {backups ? "Refresh backups" : "Show backups"}
          </Button>
          {said}
        </div>
      }
      action={
        <Button
          size="sm"
          disabled={pending || service.status !== "running" || !service.has_backup_config}
          onClick={() =>
            change(async () => {
              await call("marketplace.backup", { service: service.name });
              await read();
              return undefined;
            })
          }
        >
          Back up now
        </Button>
      }
    />
  );
}

export function MarketplaceServiceCard({
  service,
  team,
  onChanged,
}: {
  service: MarketplaceService;
  /** The team's projects, by name: those not linked may be. */
  team: readonly string[];
  onChanged: () => void;
}) {
  return (
    <section aria-label={service.name} className="rounded-lg border border-border bg-card">
      <ul className="divide-y divide-border">
        <li className="flex items-start justify-between gap-3 px-4 py-3">
          <div className="grid min-w-0 gap-1">
            <h3 className="truncate font-mono text-sm font-semibold">{service.name}</h3>
            <p className="text-sm text-muted-foreground">
              {service.template} ·{" "}
              <span className={service.status === "failed" ? "font-medium text-danger" : undefined}>
                {standing(service)}
              </span>
            </p>
          </div>
          <Confirm
            verb="Delete"
            subject={service.name}
            title={`Delete ${service.name}?`}
            consequence={deleting(service)}
            action={async () => {
              await call("marketplace.delete", { service: service.name });
              onChanged();
            }}
          />
        </li>
        <Links service={service} team={team} onChanged={onChanged} />
        <BackupBucket service={service} onChanged={onChanged} />
        <Backups service={service} onChanged={onChanged} />
      </ul>
    </section>
  );
}
