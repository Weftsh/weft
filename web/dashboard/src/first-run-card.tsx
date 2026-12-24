"use client";

// Guided first-run on Projects: Add a server → Connect GitHub & pick a repo → Deploy → Live. Driven by real
// server and project lists: until the servers have answered, no step is marked and none has a button. Skip for now is
// kept in localStorage per signed-in login.

import type { WhoAmI } from "@weft/sdk";
import { Button, Card } from "@weft/ui";
import { useState } from "react";

import {
  browserStorage,
  dismissWorthNext,
  showWorthNext,
  skipFirstRun,
  type FirstRunState,
  type FirstRunStep,
} from "./first-run.ts";
import { SERVERS_HREF, teamHref } from "./links.ts";

const STEPS: readonly {
  id: FirstRunStep;
  title: string;
  body: string;
}[] = [
  {
    id: "server",
    title: "Add your first server",
    body: "Connect a cloud account or any Linux box over SSH. Deploys wait until one is ready.",
  },
  {
    id: "repo",
    title: "Connect GitHub & pick a repo",
    body: "Weft reads only the repositories you choose and deploys them on push.",
  },
  {
    id: "deploy",
    title: "Deploy your first repo",
    body: "Open New project, pick a repository, and deploy. The build runs on your server.",
  },
  {
    id: "live",
    title: "Your app is live",
    body: "Production has an address. Open it, or copy the URL from the project page.",
  },
];

const NEXT = [
  { title: "First deploy", done: true, href: undefined as string | undefined },
  { title: "Add a custom domain", done: false, href: undefined },
  { title: "Freeze production when idle", done: false, href: undefined },
  { title: "Invite a teammate", done: false, href: teamHref("members") },
] as const;

function mark(done: boolean, current: boolean): string {
  if (done) return "border-good/40 bg-good/15 text-good";
  if (current) return "border-accent/40 bg-accent/10 text-accent";
  return "border-border bg-muted text-muted-foreground";
}

export function FirstRunCard({
  state,
  me,
  bills,
  onOpenProject,
  onSkip,
}: {
  state: FirstRunState;
  me: WhoAmI;
  bills: boolean;
  onOpenProject: () => void;
  onSkip: () => void;
}) {
  // Before the first step while it is not known which one is next.
  const at = STEPS.findIndex((step) => step.id === state.step);
  return (
    <Card className="min-w-0">
      <div className="flex min-w-0 flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 className="text-lg font-semibold tracking-tight">Get your first app live</h2>
          <p className="mt-1 text-sm text-muted-foreground">
            Four calm steps. About five minutes once a server is connected.
          </p>
        </div>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => {
            skipFirstRun(me, browserStorage());
            onSkip();
          }}
        >
          Skip for now
        </Button>
      </div>
      <ol className="mt-5 grid gap-3">
        {STEPS.map((step, index) => {
          const done = index < at || (step.id === "live" && state.live);
          const current = step.id === state.step && !state.live;
          return (
            <li
              key={step.id}
              aria-current={current ? "step" : undefined}
              className={`grid min-w-0 grid-cols-[auto_1fr] gap-3 rounded-md border px-3 py-3 ${
                current ? "border-accent/30 bg-accent/5" : "border-border"
              }`}
            >
              <span
                aria-hidden="true"
                className={`mt-0.5 flex size-6 items-center justify-center rounded-full border text-xs font-medium ${mark(done, current)}`}
              >
                {done ? "✓" : index + 1}
              </span>
              <div className="min-w-0">
                <p className="text-sm font-medium text-foreground">{step.title}</p>
                <p className="mt-0.5 text-sm text-muted-foreground">{step.body}</p>
                {step.id === "server" && current ? (
                  <div className="mt-3 flex min-w-0 flex-wrap items-center gap-3">
                    <a
                      href={SERVERS_HREF}
                      className="text-sm font-medium text-accent underline-offset-4 hover:underline"
                    >
                      Add a server
                    </a>
                    {bills ? <span className="text-xs text-muted-foreground">$5/mo includes 2 servers</span> : null}
                  </div>
                ) : null}
                {step.id === "repo" && current ? (
                  <div className="mt-3">
                    <Button type="button" variant="primary" size="sm" onClick={onOpenProject}>
                      Pick a repository
                    </Button>
                  </div>
                ) : null}
                {step.id === "deploy" && current ? (
                  <div className="mt-3">
                    <Button type="button" variant="primary" size="sm" onClick={onOpenProject}>
                      Deploy your first repo
                    </Button>
                  </div>
                ) : null}
              </div>
            </li>
          );
        })}
      </ol>
    </Card>
  );
}

export function WorthNextCard({ me }: { me: WhoAmI }) {
  const [open, setOpen] = useState(() =>
    showWorthNext({ step: "live", live: true, hasServer: true, hasProject: true }, me, browserStorage()),
  );
  if (!open) return null;
  return (
    <Card className="min-w-0">
      <div className="flex min-w-0 flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 className="text-base font-semibold tracking-tight">Worth doing next</h2>
          <p className="mt-1 text-sm text-muted-foreground">Optional polish once your first app is live.</p>
        </div>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => {
            dismissWorthNext(me, browserStorage());
            setOpen(false);
          }}
        >
          Dismiss
        </Button>
      </div>
      <ul className="mt-4 grid gap-2">
        {NEXT.map((item) => (
          <li key={item.title} className="flex min-w-0 items-center gap-2 text-sm">
            <span
              aria-hidden="true"
              className={`flex size-5 items-center justify-center rounded-full border text-[10px] ${
                item.done ? "border-good/40 bg-good/15 text-good" : "border-border text-muted-foreground"
              }`}
            >
              {item.done ? "✓" : "·"}
            </span>
            {item.href ? (
              <a href={item.href} className="text-accent underline-offset-4 hover:underline">
                {item.title}
              </a>
            ) : (
              <span className={item.done ? "text-muted-foreground" : "text-foreground"}>{item.title}</span>
            )}
          </li>
        ))}
      </ul>
    </Card>
  );
}
