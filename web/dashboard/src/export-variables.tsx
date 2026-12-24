"use client";

// Split-channel encrypted export: emails a ciphertext `.env` and shows the one-time key once in the browser
// (decision 0200). Never shows values or the blob.

import { call, type EnvExported, type Project } from "@weft/sdk";
import { Button, Card, Notice, SelectField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { Reveal } from "./reveal.tsx";
import { asApiError } from "./use-operation.ts";

function CopyField({ label, text, what }: { label: string; text: string; what: string }) {
  const [copied, setCopied] = useState<boolean>();
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  };
  return (
    <div className="grid gap-1">
      <p className="text-sm font-medium">{label}</p>
      {/* The key, and the command that holds it: not for a browser agent to read. */}
      <pre
        data-agent-hidden
        tabIndex={0}
        className="max-h-40 overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-muted px-3 py-2 font-mono text-xs text-foreground"
      >
        {text}
      </pre>
      <div className="flex flex-wrap items-center gap-3">
        <Button type="button" size="sm" variant="secondary" onClick={copy} aria-label={`Copy ${what}`}>
          Copy
        </Button>
        <span role="status" className="text-xs text-muted-foreground">
          {copied === true ? "Copied." : null}
          {copied === false ? "Not copied: select it and copy it yourself." : null}
        </span>
      </div>
    </div>
  );
}

export function ExportEncryptedEnv({ project }: { project: Project }) {
  const [error, setError] = useState<string>();
  const [exported, setExported] = useState<EnvExported>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const environment = String(new FormData(event.currentTarget).get("environment") ?? "production");
    setError(undefined);
    setExported(undefined);
    setPending(true);
    try {
      setExported(await call("env.export", { name: project.name, environment }));
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <Reveal
      quiet
      heading={<p className="text-sm text-muted-foreground">One environment, by mail</p>}
      action="Export encrypted .env"
    >
      <Card>
        <form aria-label="Export encrypted environment variables" className="grid gap-4" onSubmit={submit}>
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
          {error ? <Notice tone="error">{error}</Notice> : null}
          {exported ? (
            <div
              role="region"
              aria-label="One-time export key"
              className="grid gap-3 rounded-md border border-border bg-muted/40 p-3"
            >
              <Notice>
                Shown once — not stored or emailed; check your email for{" "}
                <span className="font-mono">{exported.filename}</span>
              </Notice>
              <p className="text-sm text-muted-foreground">
                Sent {exported.variable_count} variable
                {exported.variable_count === 1 ? "" : "s"} to {exported.sent_to_masked_email}.
              </p>
              <CopyField label="One-time key" text={exported.key} what="the one-time key" />
              <CopyField label="Decrypt command" text={exported.decrypt_command} what="the decrypt command" />
            </div>
          ) : null}
          <div>
            <Button
              type="submit"
              variant="primary"
              disabled={pending}
              focusableWhenDisabled
              data-agent-confirm={`Emails ${project.name}'s variables, encrypted, and shows the key that opens them.`}
            >
              {pending ? "Exporting…" : "Email encrypted .env"}
            </Button>
          </div>
        </form>
      </Card>
    </Reveal>
  );
}
