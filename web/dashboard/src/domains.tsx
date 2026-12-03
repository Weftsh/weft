"use client";

// A project's custom domains: add one, or remove one after typing it, as `weft domains add` and `weft domains
// remove` do. Production answers on a domain once its DNS points at the server running the project.

import { call, type Domain, type Project } from "@weft/sdk";
import { Button, Card, Confirm, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { Reveal } from "./reveal.tsx";
import { asApiError, useOperation } from "./use-operation.ts";

function AddDomain({ name, onAdded }: { name: string; onAdded: () => void }) {
  const [error, setError] = useState<string>();
  const [added, setAdded] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const domain = String(new FormData(form).get("domain") ?? "").trim();
    setError(undefined);
    setAdded(undefined);
    setPending(true);
    try {
      const made = await call("domains.add", { name, domain });
      form.reset();
      // The CLI's words, so both say the same.
      setAdded(
        `Added ${made.domain}. Point its DNS at the server running ${name} (an A or AAAA record, or a CNAME to its address); production answers on it from then on.`,
      );
      onAdded();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Add a domain" className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
        <TextField
          name="domain"
          label="Domain"
          required
          autoComplete="off"
          placeholder="www.example.com"
          description={`Production answers on it once its DNS points at the server running ${name}.`}
          hint="Say which domain."
        />
        {/* Level with the input: its label is 20px tall, then a 6px gap. */}
        <div className="sm:pt-[26px]">
          <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
            {pending ? "Adding…" : "Add domain"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {added ? <Notice>{added}</Notice> : null}
    </form>
  );
}

function Row({ project, domain, onRemoved }: { project: string; domain: Domain; onRemoved: () => void }) {
  const remove = async () => {
    await call("domains.remove", { name: project, domain: domain.domain });
    onRemoved();
  };
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
      <a href={domain.url} className="min-w-0 break-all font-mono text-sm text-accent underline-offset-4 hover:underline">
        {domain.domain}
      </a>
      <Confirm
        verb="Remove"
        subject={domain.domain}
        title={`Remove ${domain.domain}?`}
        consequence={`${project}'s production stops answering on ${domain.domain} at once, for everyone who visits it.`}
        action={remove}
      />
    </li>
  );
}

export function Domains({ project }: { project: Project }) {
  const list = useOperation("domains.list", { name: project.name });
  const domains = list.data?.domains;
  return (
    <section aria-labelledby="domains-heading" className="grid gap-3">
      <Reveal
        heading={
          <h2 id="domains-heading" className="text-base font-semibold">
            Domains
          </h2>
        }
        action="Add a domain"
        openAtFirst={domains?.length === 0}
      >
        <Card>
          <AddDomain name={project.name} onAdded={list.reload} />
        </Card>
      </Reveal>
      {list.error ? <Notice tone="error">{list.error.message}</Notice> : null}
      {!domains && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading domains…
        </p>
      ) : null}
      {domains?.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          <Words
            text={`No custom domains yet: ${project.name} answers on ${project.url.replace(/^https?:\/\//, "")}. Add one above, or run \`weft domains add ${project.name} www.example.com\`.`}
          />
        </p>
      ) : null}
      {domains?.length ? (
        <ul aria-label="Domains" className="divide-y divide-border rounded-lg border border-border bg-card">
          {domains.map((domain) => (
            <Row key={domain.domain} project={project.name} domain={domain} onRemoved={list.reload} />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
