"use client";

// The team's private networks (decision 0167): the projects in one reach each other at http://<project>.internal, and
// no other app reaches them that way. Each network is a card that says what it holds and offers what to change; "New
// network" opens a form to make one, open from the start while the team has none. The list of projects and each
// project's Access tab lead here, so the header keeps its three pages, which fit a phone.

import { call, type Network } from "@weft/sdk";
import { Card, Notice, Words } from "@weft/ui";

import { NameCreateForm } from "./name-create-form.tsx";
import { NO_NETWORKS } from "./network-words.ts";
import { Reveal, type Done } from "./reveal.tsx";
import { Shell } from "./session.tsx";
import { NetworkCard } from "./tab-code.ts";
import { useOperation, type Read } from "./use-operation.ts";

function NewNetwork({ onMade, done }: { onMade: () => void; done: Done }) {
  return (
    <NameCreateForm
      ariaLabel="Make a network"
      placeholder="shop"
      submitLabel="Make network"
      pendingLabel="Making…"
      done={done}
      create={async (name) => {
        await call("networks.create", { name });
        onMade();
        return `Made the network ${name}: put projects in it below.`;
      }}
    />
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
