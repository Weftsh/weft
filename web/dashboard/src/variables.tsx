"use client";

// A project's variables: their names and where each applies, never their values; set one, or remove one after
// typing its name (decision 0042). A deploy keeps the variables it was built with, so a change deploys again what each
// environment runs (decision 0109), and a variable set since production's deploy says production does not have it yet
// until that deploy is live.

import { call, type EnvVar, type Project } from "@weft/sdk";
import { Badge, Card, Confirm, Notice, Words } from "@weft/ui";

import { Reveal } from "./reveal.tsx";
import { appliesIn, awaitsDeploy } from "./variable-words.ts";
import { SetVariable } from "./set-variable.tsx";
import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

function Row({
  project,
  variable,
  stale,
  onRemoved,
}: {
  project: string;
  variable: EnvVar;
  stale: boolean;
  onRemoved: () => void;
}) {
  const remove = async () => {
    await call("env.unset", { name: project, key: variable.name });
    onRemoved();
  };
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
      <div className="grid min-w-0 gap-1">
        <p className="break-all font-mono text-sm font-medium">{variable.name}</p>
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
          <span>{appliesIn(variable.environments)}</span>
          <span aria-hidden="true">·</span>
          <time title={at(variable.updated_at)}>set {ago(variable.updated_at)}</time>
          {stale ? <Badge tone="busy">Production does not have it yet</Badge> : null}
        </p>
      </div>
      <Confirm
        verb="Remove"
        subject={variable.name}
        title={`Remove ${variable.name}?`}
        consequence={`Removes ${variable.name} from every environment of ${project}, and deploys again what runs so it goes without it. This cannot be undone.`}
        action={remove}
      />
    </li>
  );
}

export function Variables({ project }: { project: Project }) {
  const list = useOperation("env.list", { name: project.name });
  const variables = list.data?.variables;
  return (
    <section aria-labelledby="variables-heading" className="grid gap-3">
      <Reveal
        heading={
          <h2 id="variables-heading" className="text-base font-semibold">
            Variables
          </h2>
        }
        action="Set a variable"
        openAtFirst={variables?.length === 0}
      >
        <Card>
          <SetVariable name={project.name} onSet={list.reload} />
        </Card>
      </Reveal>
      {list.error ? <Notice tone="error">{list.error.message}</Notice> : null}
      {!variables && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading variables…
        </p>
      ) : null}
      {variables?.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          <Words text={`No variables yet. Set one above, or run \`weft env set ${project.name} NAME value\`.`} />
        </p>
      ) : null}
      {variables?.length ? (
        <ul aria-label="Variables" className="divide-y divide-border rounded-lg border border-border bg-card">
          {variables.map((variable) => (
            <Row
              key={variable.name}
              project={project.name}
              variable={variable}
              stale={awaitsDeploy(variable, project.production)}
              onRemoved={list.reload}
            />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
