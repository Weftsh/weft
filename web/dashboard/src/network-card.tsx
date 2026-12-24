"use client";

// One of the team's private networks, as `weft networks` drives it (decision 0167): what it holds in words, each
// project with a button that takes it out, a form that puts another of the team's projects in, what a preview with no
// partner of its own branch reaches, and deleting it. Each changes at once who may call whom, so every button carries
// `data-agent-confirm` and a browser agent leaves it to a person; deleting asks for the network's name first.

import { call, type Network } from "@weft/sdk";
import { Button, Confirm, Notice, SelectField } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { projectHref } from "./links.ts";
import { holds, previews } from "./network-words.ts";
import { asApiError } from "./use-operation.ts";

/** Runs a change, then has the page read the networks again; says why when the API refuses. */
function useChange(onChanged: () => void) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  async function change(work: () => Promise<unknown>) {
    setError(undefined);
    setPending(true);
    try {
      await work();
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }
  return { error, pending, change };
}

function Projects({ network, onChanged }: { network: Network; onChanged: () => void }) {
  const { error, pending, change } = useChange(onChanged);
  if (network.projects.length === 0) return null;
  return (
    <li className="grid gap-2 px-4 py-3">
      <ul aria-label={`Projects in ${network.name}`} className="grid gap-1">
        {network.projects.map((project) => (
          <li key={project} className="flex items-center justify-between gap-3">
            <a
              href={projectHref(project, "access")}
              className="min-w-6 truncate py-0.5 font-mono text-sm underline-offset-4 hover:underline"
            >
              {project}
            </a>
            <Button
              size="sm"
              variant="ghost"
              disabled={pending}
              aria-label={`Take out ${project} from ${network.name}`}
              data-agent-confirm={`${project} and the other projects in ${network.name} stop reaching each other through it at once.`}
              onClick={() => change(() => call("networks.remove", { network: network.name, project }))}
            >
              Take out
            </Button>
          </li>
        ))}
      </ul>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </li>
  );
}

function PutIn({ network, team, onChanged }: { network: Network; team: readonly string[]; onChanged: () => void }) {
  const { error, pending, change } = useChange(onChanged);
  const left = team.filter((project) => !network.projects.includes(project));
  if (left.length === 0) return null;
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const project = String(new FormData(event.currentTarget).get("project") ?? "");
    void change(() => call("networks.add", { network: network.name, project }));
  }
  return (
    <li className="px-4 py-3">
      {/* Keyed by what it holds, so once a project goes in the form starts again at "Pick one", not at the next. */}
      <form
        key={network.projects.join(" ")}
        onSubmit={submit}
        aria-label={`Put a project in ${network.name}`}
        className="flex flex-wrap items-end gap-3"
      >
        <div className="min-w-0 flex-1 sm:max-w-xs">
          <SelectField
            name="project"
            label="Project"
            required
            placeholder="Pick one"
            options={left.map((project) => ({ value: project, label: project }))}
          />
        </div>
        <Button
          type="submit"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm={`The project and every project in ${network.name} reach each other at once.`}
        >
          Put in
        </Button>
      </form>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </li>
  );
}

function Previews({ network, onChanged }: { network: Network; onChanged: () => void }) {
  const { error, pending, change } = useChange(onChanged);
  const on = network.previews_reach_production;
  const state = on ? "off" : "on";
  return (
    <li className="grid gap-2 px-4 py-3">
      <div className="grid gap-x-4 gap-y-2 sm:grid-cols-[1fr_auto] sm:items-center">
        <p className="text-sm text-muted-foreground">{previews(on)}</p>
        <div>
          <Button
            size="sm"
            disabled={pending}
            data-agent-confirm={
              on
                ? `A preview in ${network.name} whose branch another project lacks stops reaching that project's production.`
                : `A preview in ${network.name} whose branch another project lacks reaches that project's production.`
            }
            onClick={() => change(() => call("networks.previews_reach_production", { network: network.name, state }))}
          >
            {on ? "Keep previews to their branch" : "Let previews reach production"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </li>
  );
}

export function NetworkCard({
  network,
  team,
  onChanged,
}: {
  network: Network;
  /** The team's projects, by name: those not in it may be put in. */
  team: readonly string[];
  onChanged: () => void;
}) {
  return (
    <section aria-label={network.name} className="rounded-lg border border-border bg-card">
      <ul className="divide-y divide-border">
        <li className="flex items-start justify-between gap-3 px-4 py-3">
          <div className="grid min-w-0 gap-1">
            <h2 className="truncate font-mono text-sm font-semibold">{network.name}</h2>
            <p className="text-sm text-muted-foreground">{holds(network)}</p>
          </div>
          <Confirm
            verb="Delete"
            subject={network.name}
            title={`Delete the network ${network.name}?`}
            consequence={`Its projects stop reaching each other through ${network.name} at once.`}
            action={async () => {
              await call("networks.delete", { network: network.name });
              onChanged();
            }}
          />
        </li>
        <Projects network={network} onChanged={onChanged} />
        <PutIn network={network} team={team} onChanged={onChanged} />
        <Previews network={network} onChanged={onChanged} />
      </ul>
    </section>
  );
}
