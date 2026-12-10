"use client";

// The team's private networks (decision 0167): the projects in one reach each other at http://<project>.internal, and
// no other app reaches them that way. Each network is a card that says what it holds and offers what to change; "New
// network" opens a form to make one, open from the start while the team has none. The list of projects and each
// project's Access tab lead here, so the header keeps its three pages, which fit a phone.

import { call, type Network } from "@weft/sdk";
import { Button, Card, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { NO_NETWORKS } from "./network-words.ts";
import { Reveal, type Done } from "./reveal.tsx";
import { Shell } from "./session.tsx";
import { NetworkCard } from "./tab-code.ts";
import { asApiError, useOperation, type Read } from "./use-operation.ts";

function NewNetwork({ onMade, done }: { onMade: () => void; done: Done }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const name = String(new FormData(event.currentTarget).get("name") ?? "").trim();
    setError(undefined);
    setPending(true);
    try {
      await call("networks.create", { name });
      onMade();
      done(`Made the network ${name}: put projects in it below.`);
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }
  return (
    <form onSubmit={submit} aria-label="Make a network" className="grid gap-3">
      <div className="flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1 sm:max-w-xs">
          <TextField
            name="name"
            label="Name"
            required
            autoComplete="off"
            spellCheck={false}
            placeholder="shop"
            hint="Lowercase letters, digits and hyphens, up to 30."
          />
        </div>
        <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled className="sm:mt-6">
          {pending ? "Making…" : "Make network"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}

function NetworkList({ read, team }: { read: Read<readonly Network[]>; team: readonly string[] }) {
  if (read.error) return <Notice tone="error">{read.error.message}</Notice>;
  if (!read.data) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading networks…
      </p>
    );
  }
  if (read.data.length === 0) {
    return (
      <Card>
        <p className="text-sm">
          <Words text={NO_NETWORKS} />
        </p>
      </Card>
    );
  }
  return (
    <div className="grid gap-4">
      {read.data.map((network) => (
        <NetworkCard key={network.name} network={network} team={team} onChanged={read.reload} />
      ))}
    </div>
  );
}

function Networks() {
  const networks = useOperation("networks.list", {});
  const projects = useOperation("projects.list", {});
  const team = (projects.data ?? []).map((project) => project.name);
  return (
    <div className="grid gap-6">
      <Reveal
        heading={
          <div className="grid max-w-prose gap-1">
            <h1 className="text-2xl font-semibold tracking-tight">Networks</h1>
            <p className="text-sm text-muted-foreground">
              The projects in one network reach each other at http://&lt;project&gt;.internal, and no other app reaches
              them that way. A project can be in several.
            </p>
          </div>
        }
        action="New network"
        openAtFirst={networks.data?.length === 0}
      >
        {(done) => <NewNetwork onMade={networks.reload} done={done} />}
      </Reveal>
      <NetworkList read={networks} team={team} />
    </div>
  );
}

export function NetworksPage() {
  return <Shell>{() => <Networks />}</Shell>;
}
