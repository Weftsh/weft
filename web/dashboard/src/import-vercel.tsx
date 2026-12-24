"use client";

// Moving a project from Vercel, as `weft import vercel` does: the Vercel project, a token that can read it (used for
// this import and never kept; a browser agent is not let read it back, `data-agent-secret`), the Vercel team when it
// is under one, and the Weft project to make or add to. What the import did is said as the CLI says it, and what it
// left behind is listed with what to do instead, in the API's words.

import { call, type ImportReport } from "@weft/sdk";
import { Button, Card, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent, type ReactNode } from "react";

import { Advanced } from "./advanced.tsx";
import { carriedBuild } from "./build-words.ts";
import { switchClosing, switchSteps } from "./switch-words.ts";
import { projectHref } from "./links.ts";
import { asApiError } from "./use-operation.ts";

const list = (items: readonly string[]) => (items.length === 0 ? "none" : items.join(", "));

function Report({ from, report }: { from: string; report: ImportReport }) {
  const name = report.project.name;
  const into = report.created ? `as a new project, ${name}` : `into ${name}, which the team had`;
  const carried = carriedBuild(report.build);
  const steps = switchSteps(report);
  const closing = switchClosing(report);
  return (
    <div className="grid gap-3">
      <Notice>
        {`Imported ${from} from Vercel ${into}. Variables: ${list(report.variables)}. Domains: ${list(report.domains)}.`}
      </Notice>
      {carried ? (
        <p className="text-sm">
          <Words text={carried} />
        </p>
      ) : null}
      {report.not_carried_over.length > 0 ? (
        <div className="grid gap-2">
          <h3 className="text-sm font-semibold">Not carried over</h3>
          <ul aria-label="Not carried over" className="grid list-disc gap-1 pl-5 text-sm">
            {report.not_carried_over.map((line) => (
              <li key={line}>
                <Words text={line} />
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {steps.length > 0 ? (
        <div className="grid gap-2">
          <h3 className="text-sm font-semibold">The switch from Vercel</h3>
          <ol aria-label="The switch from Vercel" className="grid list-decimal gap-1 pl-5 text-sm">
            {steps.map((step) => (
              <li key={step}>
                <Words text={step} />
              </li>
            ))}
          </ol>
          {closing ? <p className="text-sm text-muted-foreground">{closing}</p> : null}
        </div>
      ) : null}
      <p className="text-sm">
        <a
          href={projectHref(name)}
          className="inline-block py-0.5 font-medium text-accent underline-offset-4 hover:underline"
        >
          Open {name}
        </a>
        {/* With steps to follow, the first says how to deploy it. */}
        {steps.length > 0 ? "." : <Words text={` to deploy it, or run \`weft deploy ${name}\`.`} />}
      </p>
    </div>
  );
}

/** `other`: the way to make a project another way instead, beside the heading. */
export function ImportVercel({ onImported, other }: { onImported: () => void; other?: ReactNode }) {
  const [error, setError] = useState<string>();
  const [done, setDone] = useState<{ from: string; report: ImportReport }>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const text = (key: string) => String(data.get(key) ?? "").trim();
    const from = text("vercel_project");
    const team = text("vercel_team");
    const name = text("name");
    setError(undefined);
    setDone(undefined);
    setPending(true);
    try {
      const report = await call("import.vercel", {
        vercel_project: from,
        vercel_token: text("vercel_token"),
        ...(team ? { vercel_team: team } : {}),
        ...(name ? { name } : {}),
      });
      form.reset();
      setDone({ from, report });
      onImported();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <Card title="Import from Vercel" actions={other}>
      <form onSubmit={submit} aria-label="Import from Vercel" className="grid gap-4">
        <p className="text-sm text-muted-foreground">
          Its repository, root directory, build settings, variables for production and previews, and custom domains.
        </p>
        <TextField
          name="vercel_project"
          label="Vercel project"
          required
          autoComplete="off"
          spellCheck={false}
          description="Its name or id on Vercel."
          hint="Say which Vercel project to import."
        />
        <TextField
          name="vercel_token"
          label="Vercel token"
          required
          secret
          autoComplete="off"
          spellCheck={false}
          description="One that can read the project. Used for this import and never kept."
          hint="Paste a Vercel token."
        />
        <Advanced defaults="a project of your own on Vercel, made here with its Vercel name">
          <TextField
            name="vercel_team"
            label="Vercel team"
            autoComplete="off"
            spellCheck={false}
            description="Its id or slug, if the project is under a team."
          />
          <TextField
            name="name"
            label="Weft project"
            autoComplete="off"
            spellCheck={false}
            description="Empty to use Vercel's name. Name a project the team has to import into it."
          />
        </Advanced>
        <div>
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm="The repository's code is built and runs on the team's servers, with its variables from Vercel."
          >
            {pending ? "Importing…" : "Import"}
          </Button>
        </div>
        {error ? <Notice tone="error">{error}</Notice> : null}
        {done ? <Report from={done.from} report={done.report} /> : null}
      </form>
    </Card>
  );
}
