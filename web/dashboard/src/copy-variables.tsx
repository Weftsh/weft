"use client";

// Copy variables from another project on the same team: preview names and overwrite flags, then server-side copy
// (decision 0200). Never shows plaintext values.

import { call, type EnvCopied, type Project } from "@weft/sdk";
import { Badge, Button, Card, CheckboxField, Notice, SelectField } from "@weft/ui";
import { useRef, useState, type FormEvent } from "react";

import { asApiError } from "./api-error.ts";
import { Reveal } from "./reveal.tsx";
import { useOperation } from "./use-operation.ts";

function previewWords(preview: EnvCopied): string {
  const parts = [
    ...(preview.copied ?? []).map((name) => `${name} (new)`),
    ...(preview.overwritten ?? []).map((name) => `${name} (will overwrite)`),
    ...(preview.skipped ?? []).map((name) => `${name} (exists)`),
  ];
  return parts.length > 0 ? parts.join(", ") : "Nothing to copy.";
}

export function CopyVariables({ project, onCopied }: { project: Project; onCopied: () => void }) {
  const projects = useOperation("projects.list", {}, undefined, { drawn: false });
  const others = (projects.data ?? []).filter((p) => p.name !== project.name);
  const [error, setError] = useState<string>();
  const [done, setDone] = useState<string>();
  const [preview, setPreview] = useState<EnvCopied>();
  const [pending, setPending] = useState(false);
  const [pendingKind, setPendingKind] = useState<"preview" | "copy">();
  const dryRunRef = useRef(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const dryRun = dryRunRef.current;
    dryRunRef.current = false;
    const form = event.currentTarget;
    const values = new FormData(form);
    const from = String(values.get("from") ?? "").trim();
    const environment = String(values.get("environment") ?? "production");
    const overwrite = values.get("overwrite") === "yes";
    if (!from) {
      setError("Choose a project to copy from.");
      return;
    }
    setError(undefined);
    setDone(undefined);
    setPending(true);
    setPendingKind(dryRun ? "preview" : "copy");
    try {
      const result = await call("env.copy_from", {
        name: project.name,
        from,
        environment,
        overwrite,
        dry_run: dryRun,
        no_redeploy: false,
      });
      if (dryRun) {
        setPreview(result);
      } else {
        setPreview(undefined);
        const n = (result.copied?.length ?? 0) + (result.overwritten?.length ?? 0);
        setDone(n === 0 ? `Nothing copied from ${from}.` : `Copied ${n} variable${n === 1 ? "" : "s"} from ${from}.`);
        form.reset();
        onCopied();
      }
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
      setPendingKind(undefined);
    }
  }

  if (others.length === 0) {
    return null;
  }

  return (
    <Reveal
      quiet
      heading={<p className="text-sm text-muted-foreground">From another project</p>}
      action="Copy from project"
    >
      <Card>
        <form aria-label="Copy variables from another project" className="grid gap-4" onSubmit={submit}>
          <SelectField
            name="from"
            label="Source project"
            required
            hint="Choose a project on this team."
            placeholder="Choose a project"
            options={others.map((p) => ({ value: p.name, label: p.name }))}
          />
          <SelectField
            name="environment"
            label="Environment"
            required
            defaultValue="production"
            options={[
              { value: "production", label: "Production" },
              { value: "preview", label: "Previews" },
            ]}
          />
          <CheckboxField name="overwrite" value="yes" label="Overwrite existing names" />
          {preview ? (
            <div className="grid gap-2 rounded-md border border-border bg-muted/40 p-3 text-sm">
              <p className="font-medium">Preview from {preview.from}</p>
              <ul className="grid gap-1" aria-label="Copy preview">
                {(preview.copied ?? []).map((name) => (
                  <li key={`new-${name}`} className="flex flex-wrap items-center gap-2 text-xs">
                    <span className="font-mono">{name}</span>
                  </li>
                ))}
                {(preview.overwritten ?? []).map((name) => (
                  <li key={`ow-${name}`} className="flex flex-wrap items-center gap-2 text-xs">
                    <span className="font-mono">{name}</span> <Badge tone="busy">Will overwrite</Badge>
                  </li>
                ))}
                {(preview.skipped ?? []).map((name) => (
                  <li key={`sk-${name}`} className="flex flex-wrap items-center gap-2 text-xs">
                    <span className="font-mono">{name}</span> <Badge>Exists</Badge>
                  </li>
                ))}
              </ul>
              <p className="text-xs text-muted-foreground">{previewWords(preview)}</p>
            </div>
          ) : null}
          {error ? <Notice tone="error">{error}</Notice> : null}
          {done ? <Notice>{done}</Notice> : null}
          <div className="flex flex-wrap gap-2">
            <Button
              type="submit"
              variant="secondary"
              disabled={pending}
              focusableWhenDisabled
              onClick={() => {
                dryRunRef.current = true;
              }}
            >
              {pendingKind === "preview" ? "Working…" : "Preview"}
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={pending}
              focusableWhenDisabled
              data-agent-confirm={`${project.name}'s code reads every variable copied to it.`}
              onClick={() => {
                dryRunRef.current = false;
              }}
            >
              {pendingKind === "copy" ? "Copying…" : "Copy variables"}
            </Button>
          </div>
        </form>
      </Card>
    </Reveal>
  );
}
