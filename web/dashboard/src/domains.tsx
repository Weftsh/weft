"use client";

// A project's custom domains: add one, or remove one after typing it, as `weft domains add` and `weft domains
// remove` do. Each says the one DNS record to make for it (decision 0064), and where it stands as a visitor finds it
// (decision 0098): a badge, and until it is live, what it waits for. While a domain resolves to Cloudflare and
// Cloudflare is not in front of the project, a line says so, with the button that puts it there (decision 0102). A
// private project, which can have none, says why in their place (decision 0167).

import { call, type Domain, type Project } from "@weft/sdk";
import { Badge, Button, Card, Confirm, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { CloudflareInFront } from "./cloudflare-in-front.tsx";
import { added as addedWords, noDomainWhilePrivate, standing, waiting, where } from "./domain-words.ts";
import { cloudflareNotInFront } from "./firewall-words.ts";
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
      // The CLI's words, so both say the same; the record itself is in the domain's row.
      setAdded(addedWords(name, made));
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
          description="Weft then says the one DNS record to make for it."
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

/** The record to make for a domain, as a DNS provider's form asks for it; or when there will be one. */
function Records({ project, domain }: { project: string; domain: Domain }) {
  if (!domain.records?.length) return <p className="text-sm text-muted-foreground">{waiting(project)}</p>;
  return (
    // Fixed columns, so every row's record lines up with the next; the zone is the domain above it, less the name.
    <table className="w-full max-w-xl table-fixed text-left text-sm">
      <caption className="sr-only">{where(domain)}</caption>
      <colgroup>
        <col className="w-16 sm:w-20" />
        <col className="w-24 sm:w-32" />
        <col />
      </colgroup>
      <thead className="text-xs text-muted-foreground">
        <tr>
          <th scope="col" className="font-medium">
            Type
          </th>
          <th scope="col" className="font-medium">
            Name
          </th>
          <th scope="col" className="font-medium">
            Value
          </th>
        </tr>
      </thead>
      <tbody className="font-mono">
        {domain.records.map((record) => (
          <tr key={`${record.type} ${record.value}`}>
            <td className="pr-4 align-top">{record.type}</td>
            <td className="break-all pr-4 align-top">{record.name}</td>
            <td className="break-all align-top">{record.value}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Row({ project, domain, onRemoved }: { project: string; domain: Domain; onRemoved: () => void }) {
  const remove = async () => {
    await call("domains.remove", { name: project, domain: domain.domain });
    onRemoved();
  };
  const stands = standing(domain);
  return (
    <li aria-label={domain.domain} className="grid gap-2 px-4 py-3">
      {/* Remove stays at the top right; on a phone the badge goes under the domain rather than Remove. */}
      <div className="flex items-start justify-between gap-2">
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1 pt-1.5">
          <a
            href={domain.url}
            className="min-w-0 break-all font-mono text-sm text-accent underline-offset-4 hover:underline"
          >
            {domain.domain}
          </a>
          {stands ? <Badge tone={stands.tone}>{stands.badge}</Badge> : null}
        </div>
        <Confirm
          verb="Remove"
          subject={domain.domain}
          title={`Remove ${domain.domain}?`}
          consequence={`${project}'s production stops answering on ${domain.domain} at once, for everyone who visits it.`}
          action={remove}
        />
      </div>
      {stands?.said ? <p className="text-sm text-muted-foreground">{stands.said}</p> : null}
      <Records project={project} domain={domain} />
    </li>
  );
}

/** While a domain resolves to Cloudflare and Cloudflare is not in front, says so, with the button that puts it there. */
function PutCloudflareInFront({ name }: { name: string }) {
  const firewall = useOperation("firewall.show", { name });
  if (!firewall.data || firewall.data.cloudflare) return null;
  return (
    <div className="grid justify-items-start gap-2 rounded-lg border border-border bg-card px-4 py-3 sm:flex sm:items-center sm:justify-between sm:gap-4">
      <p className="text-sm text-muted-foreground">{cloudflareNotInFront(name)}</p>
      <div className="shrink-0">
        <CloudflareInFront name={name} on={false} onChanged={firewall.reload} />
      </div>
    </div>
  );
}

export function Domains({ project }: { project: Project }) {
  if (!project.private) return <DomainList project={project} />;
  // A private project has none, and the control plane refuses one (decision 0167): nothing offers to add one.
  return (
    <section aria-labelledby="domains-heading" className="grid gap-3">
      <h2 id="domains-heading" className="text-base font-semibold">
        Domains
      </h2>
      <p className="text-sm text-muted-foreground">
        <Words text={noDomainWhilePrivate(project.name)} />
      </p>
    </section>
  );
}

function DomainList({ project }: { project: Project }) {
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
      {domains?.some((domain) => domain.status === "cloudflare") ? <PutCloudflareInFront name={project.name} /> : null}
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
