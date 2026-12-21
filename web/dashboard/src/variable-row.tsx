"use client";

// One variable's row: name, environments, when it was set, and a stale badge when production has not taken it
// yet. Edit pre-fills name and scopes; Remove asks for the name. Values stay sealed — never revealed here
// (decision 0200).

import { call, type EnvVar, type Project } from "@weft/sdk";
import { Badge, Button, Confirm } from "@weft/ui";
import { useState } from "react";

import { SetVariable } from "./set-variable.tsx";
import { appliesIn, awaitsDeploy } from "./variable-words.ts";
import { ago, at } from "./when.ts";

export function VariableRow({
  project,
  variable,
  production,
  onChanged,
}: {
  project: string;
  variable: EnvVar;
  production: Project["production"];
  onChanged: () => void;
}) {
  const stale = awaitsDeploy(variable, production);
  const [editing, setEditing] = useState(false);

  const remove = async () => {
    await call("env.unset", { name: project, key: variable.name });
    onChanged();
  };

  if (editing) {
    return (
      <li className="px-4 py-3">
        <SetVariable
          name={project}
          draft={{
            key: variable.name,
            environments: variable.environments,
            editing: true,
          }}
          onSet={onChanged}
          onCancel={() => setEditing(false)}
        />
      </li>
    );
  }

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
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          size="sm"
          variant="secondary"
          onClick={() => setEditing(true)}
          aria-label={`Edit ${variable.name}`}
        >
          Edit
        </Button>
        <Confirm
          verb="Remove"
          subject={variable.name}
          title={`Remove ${variable.name}?`}
          consequence={`Removes ${variable.name} from every environment of ${project}, and deploys again what runs so it goes without it. This cannot be undone.`}
          action={remove}
        />
      </div>
    </li>
  );
}
