"use client";

// Making a project and deploying it: pick a repository, get a URL (the PRD's first run). The form makes the project
// with `projects.create`, deploys its production branch with `deployments.create`, as `weft projects create` then
// `weft deploy` do, and opens the project's page, where the build runs and its address appears. What the API says
// is wrong with a value is shown as it said it, and the form keeps what was typed.

import { call } from "@weft/sdk";
import { Button, Card, TextField } from "@weft/ui";
import { useRouter } from "next/navigation";
import { useState, type FormEvent, type ReactNode } from "react";

import { Advanced } from "./advanced.tsx";
import { projectHref } from "./links.ts";
import { Refused } from "./refused.tsx";
import { RepositoryField } from "./repository-field.tsx";
import { asApiError } from "./use-operation.ts";

const text = (form: FormData, name: string) => String(form.get(name) ?? "").trim();

/** `other`: the way to make one another way instead, beside the heading. */
export function NewProject({ onMade, other }: { onMade: () => void; other?: ReactNode }) {
  const router = useRouter();
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);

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
        <TextField
          name="name"
          label="Name"
          required
          autoComplete="off"
          description="Lowercase letters, digits and single hyphens: it is part of every address the project gets."
          hint="Give the project a name."
        />
        <RepositoryField />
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
            <Button type="submit" variant="primary" disabled={pending} focusableWhenDisabled>
              {pending ? "Deploying…" : "Deploy"}
            </Button>
          </div>
        </div>
      </form>
    </Card>
  );
}
