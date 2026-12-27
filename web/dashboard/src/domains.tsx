"use client";

// A project's custom domains: add one, or remove one after typing it, as `weft domains add` and `weft domains
// remove` do. Each says the one DNS record to make for it (decision 0064), as a table of Type, Name and Value with a
// Copy button for each, and where it stands as a visitor finds it (decision 0098): a badge, its DNS and HTTPS checks
// apart, and until it is live, what it waits for. Before any domain is added, the records a custom domain would need
// are shown from where production is reached now, so its DNS can be made up front. While a domain resolves to
// Cloudflare and Cloudflare is not in front of the project, a line says so, with the button that puts it there
// (decision 0102). A private project, which can have none, says why in their place (decision 0167).

import { call, type Domain, type DomainRecord, type DomainTarget, type Project } from "@weft/sdk";
import { Badge, Button, Card, Confirm, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { asApiError } from "./api-error.ts";
import { CloudflareInFront } from "./cloudflare-in-front.tsx";
import {
  added as addedWords,
  checks,
  noDomainWhilePrivate,
  standing,
  targetRecords,
  targetSaid,
  waiting,
  where,
  type Check,
} from "./domain-words.ts";
import { cloudflareNotInFront } from "./firewall-words.ts";
import { NotRead } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { useOperation } from "./use-operation.ts";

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
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm={`${name}'s production answers at the domain once its DNS points here.`}
          >
            {pending ? "Adding…" : "Add domain"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {added ? <Notice>{added}</Notice> : null}
    </form>
  );
}

/** Copies `text`, and says so in words a screen reader announces; named for what it copies. */
function Copy({ text, what }: { text: string; what: string }) {
  const [copied, setCopied] = useState<boolean>();
  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }
  return (
    <span className="inline-flex items-center gap-2">
      <Button size="sm" variant="secondary" onClick={copy} aria-label={`Copy ${what}`}>
        Copy
      </Button>
      <span role="status" className="text-xs text-muted-foreground">
        {copied === true ? "Copied." : null}
        {copied === false ? "Not copied: select it and copy it yourself." : null}
      </span>
    </span>
  );
}

/** A record's value with its Copy button beside it. */
function Copyable({ value, what }: { value: string; what: string }) {
  return (
    <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <span className="min-w-0 break-all font-mono">{value}</span>
      <Copy text={value} what={what} />
    </span>
  );
}

/** The record to make for a domain, as a DNS provider's form asks for it; or when there will be one. */
function Records({ project, domain }: { project: string; domain: Domain }) {
  if (!domain.records?.length) return <p className="text-sm text-muted-foreground">{waiting(project)}</p>;
  const cell = (field: string, record: DomainRecord) =>
    `the ${field} of the ${record.type} record for ${domain.domain}`;
  return (
    // On a wide screen, fixed columns line every row's record up with the next; on a phone each record is stacked,
    // labelled, so the values and their Copy buttons fit without scrolling sideways.
    <div role="table" aria-label={`DNS record for ${domain.domain}`} className="grid max-w-2xl gap-2 text-sm">
      <p className="text-muted-foreground">{where(domain)}:</p>
      <div role="row" className="hidden text-xs text-muted-foreground sm:grid sm:grid-cols-[4rem_11rem_1fr] sm:gap-4">
        <span role="columnheader" className="font-medium">
          Type
        </span>
        <span role="columnheader" className="font-medium">
          Name
        </span>
        <span role="columnheader" className="font-medium">
          Value
        </span>
      </div>
      {domain.records.map((record) => (
        <div
          role="row"
          key={`${record.type} ${record.value}`}
          className="grid gap-2 sm:grid-cols-[4rem_11rem_1fr] sm:items-center sm:gap-4"
        >
          <div role="cell" className="flex flex-wrap items-center gap-x-2">
            <span aria-hidden="true" className="text-xs text-muted-foreground sm:hidden">
              Type
            </span>
            <span className="font-mono">{record.type}</span>
          </div>
          <div role="cell" className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
            <span aria-hidden="true" className="text-xs text-muted-foreground sm:hidden">
              Name
            </span>
            <Copyable value={record.name} what={cell("name", record)} />
          </div>
          <div role="cell" className="min-w-0">
            <span aria-hidden="true" className="mr-2 text-xs text-muted-foreground sm:hidden">
              Value
            </span>
            <Copyable value={record.value} what={cell("value", record)} />
          </div>
        </div>
      ))}
    </div>
  );
}

/** A domain's DNS and HTTPS checks, each on its own line. */
function Checks({ domain }: { domain: Domain }) {
  const found = checks(domain);
  if (!found) return null;
  const line = (label: string, check: Check) => (
    <div className="flex min-w-0 gap-2 text-sm">
      <dt className="w-12 shrink-0 font-medium">{label}</dt>
      <dd className="min-w-0 text-muted-foreground">{check.said}</dd>
    </div>
  );
  return (
    <dl aria-label={`Checks for ${domain.domain}`} className="grid gap-1">
      {line("DNS", found.dns)}
      {line("HTTPS", found.https)}
    </dl>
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
            className="min-w-0 break-all py-0.5 font-mono text-sm text-accent underline-offset-4 hover:underline"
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
      <Checks domain={domain} />
      <Records project={project} domain={domain} />
    </li>
  );
}

/** Before any domain is added: the records a custom domain of the project would need, with Copy buttons. */
function Target({ project, target }: { project: string; target: DomainTarget | undefined }) {
  const records = targetRecords(target);
  if (!records.length) return null;
  return (
    <div
      role="region"
      aria-label="Where custom domains point"
      className="grid gap-2 rounded-lg border border-border bg-card px-4 py-3 text-sm"
    >
      <p className="text-muted-foreground">{targetSaid(project)}</p>
      <ul className="grid gap-2">
        {records.map((record) => (
          <li key={`${record.type} ${record.value}`} className="grid gap-1 sm:grid-cols-[4rem_1fr] sm:gap-4">
            <span className="font-mono">{record.type}</span>
            <span className="grid min-w-0 gap-1">
              <span className="text-muted-foreground">{record.applies}</span>
              <Copyable value={record.value} what={`the ${record.type} value ${record.value}`} />
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** While a domain resolves to Cloudflare and Cloudflare is not in front, says so, with the button that puts it there. */
function PutCloudflareInFront({ name }: { name: string }) {
  const firewall = useOperation("firewall.show", { name });
  if (!firewall.data || firewall.data.cloudflare) return null;
  return (
    // Why it was refused stands under the button, in at most half the row, as in a Setting.
    <div className="grid gap-2 rounded-lg border border-border bg-card px-4 py-3 sm:grid-cols-[1fr_fit-content(50%)] sm:items-center sm:gap-4">
      <p className="text-sm text-muted-foreground">{cloudflareNotInFront(name)}</p>
      <div className="grid justify-items-start gap-2 sm:justify-items-end">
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
      <NotRead read={list} what="the domains" />
      {!domains && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading domains…
        </p>
      ) : null}
      {domains?.length === 0 ? (
        <>
          <Target project={project.name} target={list.data?.target} />
          <p className="text-sm text-muted-foreground">
            <Words
              text={`No custom domains yet: ${project.name} answers on ${project.url.replace(/^https?:\/\//, "")}. Add one above, or run \`weft domains add ${project.name} www.example.com\`.`}
            />
          </p>
        </>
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
