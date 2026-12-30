"use client";

// The team's private networks (decision 0167): the projects in one reach each other at http://<project>.internal, and
// no other app reaches them that way. Each network is a card that says what it holds and offers what to change; "New
// network" opens a form to make one, open from the start while the team has none. The list of projects and each
// project's Access tab lead here, not the header.

import type { Network } from "@weft/sdk";
import { Card, Words } from "@weft/ui";

import { NO_NETWORKS } from "./network-words.ts";
import { NotRead } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { Shell } from "./session.tsx";
import { NetworkCard, NewNetwork } from "./tab-code.ts";
import { useOperation, type Read } from "./use-operation.ts";

function NetworkList({ read, team }: { read: Read<readonly Network[]>; team: readonly string[] }) {
  if (read.error) return <NotRead read={read} what="the networks" />;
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
  const projects = useOperation("projects.list", {}, undefined, { drawn: false });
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
  return <Shell page="Networks">{() => <Networks />}</Shell>;
}
