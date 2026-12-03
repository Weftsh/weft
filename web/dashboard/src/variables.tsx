"use client";

// A project's variables: their names and where each applies, never their values; set one, or remove one after
// typing its name (decision 0042). Changes apply from the next deploy, as the CLI says too.

import { call, type EnvVar, type Project } from "@weft/sdk";
import { Badge, Card, Confirm, Notice, Words } from "@weft/ui";

import { SetVariable } from "./set-variable.tsx";
import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

const PLACE: Record<string, string> = { production: "Production", preview: "Previews" };

function Row({ project, variable, onRemoved }: { project: string; variable: EnvVar; onRemoved: () => void }) {
  const remove = async () => {
    await call("env.unset", { name: project, key: variable.name });
    onRemoved();
  };
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
      <div className="grid min-w-0 gap-1">
        <p className="break-all font-mono text-sm font-medium">{variable.name}</p>
        <p className="flex flex-wrap items-center gap-2">
          {variable.environments.map((environment) => (
            <Badge key={environment}>{PLACE[environment] ?? environment}</Badge>
          ))}
          <time className="text-xs text-muted-foreground" title={at(variable.updated_at)}>
            set {ago(variable.updated_at)}
          </time>
        </p>
      </div>
      <Confirm
        verb="Remove"
        subject={variable.name}
        title={`Remove ${variable.name}?`}
        consequence={`Removes ${variable.name} from every environment of ${project}: deploys from now on run without it. This cannot be undone.`}
        action={remove}
      />
    </li>
  );
}

export function Variables({ project }: { project: Project }) {
  const list = useOperation("env.list", { name: project.name });
  const variables = list.data?.variables;
  return (
    <div className="grid gap-6">
      <Card title="Set a variable">
        <SetVariable name={project.name} onSet={list.reload} />
      </Card>
      <section aria-labelledby="variables-heading" className="grid gap-3">
        <h2 id="variables-heading" className="text-base font-semibold">
          Variables
        </h2>
        {list.error ? <Notice tone="error">{list.error.message}</Notice> : null}
        {!variables && !list.error ? (
          <p aria-busy="true" className="text-sm text-muted-foreground">
            Loading variables…
          </p>
        ) : null}
        {variables?.length === 0 ? (
          <Card>
            <p className="text-sm">
              <Words text={`No variables yet. Set one above, or run \`weft env set ${project.name} NAME value\`.`} />
            </p>
          </Card>
        ) : null}
        {variables?.length ? (
          <ul aria-label="Variables" className="divide-y divide-border rounded-lg border border-border bg-card">
            {variables.map((variable) => (
              <Row key={variable.name} project={project.name} variable={variable} onRemoved={list.reload} />
            ))}
          </ul>
        ) : null}
      </section>
    </div>
  );
}
