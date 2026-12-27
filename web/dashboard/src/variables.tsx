"use client";

// A project's variables: names and where each applies; inline edit; copy from another project on the same team;
// split-channel encrypted export (decisions 0042, 0109, 0198). Values are never revealed in the browser.

import { type Project } from "@weft/sdk";
import { Card, Words } from "@weft/ui";

import { CopyVariables } from "./copy-variables.tsx";
import { ExportEncryptedEnv } from "./export-variables.tsx";
import { NotRead } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { SetVariable } from "./set-variable.tsx";
import { useOperation } from "./use-operation.ts";
import { VariableRow } from "./variable-row.tsx";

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
      <NotRead read={list} what="the variables" />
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
            <VariableRow
              key={variable.name}
              project={project.name}
              variable={variable}
              production={project.production}
              onChanged={list.reload}
            />
          ))}
        </ul>
      ) : null}
      {/* Used once in a project's life, so under the list, and only once it has answered: it would push them down. */}
      {variables || list.error ? (
        <>
          <CopyVariables project={project} onCopied={list.reload} />
          <ExportEncryptedEnv project={project} />
        </>
      ) : null}
    </section>
  );
}
