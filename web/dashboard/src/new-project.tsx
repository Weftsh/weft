"use client";

// Making a project and deploying it: pick a repository, get a URL (the PRD's first run). The form makes the project
// with `projects.create`, deploys its production branch with `deployments.create`, as `weft projects create` then
// `weft deploy` do, and opens the project's page, where the build runs and its address appears. Picking a listed
// repository prefills the project name (editable) and shows a calm preview of the future free host.

import { call } from "@weft/sdk";
import { Button, Card, TextField } from "@weft/ui";
import { useRouter } from "next/navigation";
import { useState, type FormEvent, type ReactNode } from "react";

import { Advanced } from "./advanced.tsx";
import { projectHref } from "./links.ts";
import { futureHost, slugifyRepo } from "./new-project-name.ts";
import { Refused } from "./refused.tsx";
import { RepositoryField, type RepoChoice } from "./repository-field.tsx";
import { asApiError } from "./use-operation.ts";

const text = (form: FormData, name: string) => String(form.get(name) ?? "").trim();

/** `other`: the way to make one another way instead, beside the heading. `appsDomain`: what `whoami` said, if it did. */
export function NewProject({
  onMade,
  other,
  appsDomain,
}: {
  onMade: () => void;
  other?: ReactNode;
  appsDomain: string | undefined;
}) {
  const router = useRouter();
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  const [name, setName] = useState("");
  const [autoName, setAutoName] = useState<string>();
  const host = futureHost(name, appsDomain);

  function pick(choice: RepoChoice) {
    const slug = slugifyRepo(choice.repo);
    if (!slug) return;
    // Prefill only when the name is empty or still the last auto-filled value, so a typed name is not overwritten.
    if (!name || name === autoName) {
      setName(slug);
      setAutoName(slug);
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const values = new FormData(form);
    const root = text(values, "root_directory");
    const branch = text(values, "production_branch");
    setPending(true);
    setError(undefined);
    try {
      const inputs = { name: text(values, "name"), repo: text(values, "repo") };
      const project = await call("projects.create", {
        ...inputs,
        ...(root ? { root_directory: root } : {}),
        ...(branch ? { production_branch: branch } : {}),
      });
      onMade();
      try {
        await call("deployments.create", { name: project.name });
      } catch (thrown) {
        // Made, but not deployed: the project is in the list, and its page deploys it once whatever stopped this is fixed.
        form.reset();
        setError(`Made ${project.name}, but its deploy was refused: ${asApiError(thrown).message}`);
        return;
      }
      router.push(projectHref(project.name));
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <Card title="From a GitHub repository" actions={other}>
      <form onSubmit={submit} aria-label="New project" className="grid gap-4 sm:grid-cols-2 sm:gap-x-3">
        <div className="grid min-w-0 content-start gap-1.5 sm:col-span-2 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end sm:gap-x-4">
          <TextField
            name="name"
            label="Name"
            required
            autoComplete="off"
            value={name}
            onValueChange={setName}
            description="Lowercase letters, digits and single hyphens: it is part of every address the project gets."
            hint="Give the project a name."
          />
          {host ? (
            <p className="min-w-0 pb-6 text-xs text-muted-foreground sm:max-w-xs sm:text-right" aria-live="polite">
              Will live at <span className="break-all font-mono text-foreground">{host}</span>
            </p>
          ) : (
            <span className="hidden sm:block" />
          )}
        </div>
        <RepositoryField onPicked={pick} />
        <Advanced
          defaults="the repository's default branch deploys to production, built from its root"
          className="sm:col-span-2"
        >
          <TextField
            name="root_directory"
            label="Root directory"
            autoComplete="off"
            spellCheck={false}
            placeholder="apps/web"
            description="Leave it empty unless the app is in a folder of the repository."
          />
          <TextField
            name="production_branch"
            label="Production branch"
            autoComplete="off"
            spellCheck={false}
            placeholder="main"
            description="Its deploys go to production; every other branch gets a preview."
          />
        </Advanced>
        <div className="grid gap-3 sm:col-span-2">
          {error ? <Refused text={error} /> : null}
          <div>
            <Button
              type="submit"
              variant="primary"
              disabled={pending}
              focusableWhenDisabled
              data-agent-confirm="The repository's code is built and runs on the team's servers."
            >
              {pending ? "Deploying…" : "Deploy"}
            </Button>
          </div>
        </div>
      </form>
    </Card>
  );
}
