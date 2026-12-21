"use client";

// The repository a new project builds. When Weft's GitHub App reads repositories for the team, they are shown as a
// searchable list (private/public, default branch) the person can pick; typing still filters, and a free-text
// owner/name remains valid. A team it reads nothing for yet is told how a private repository gets read (decision 0045).

import { Badge, Button, TextField } from "@weft/ui";
import { useId, useMemo, useState } from "react";

import { useOperation } from "./use-operation.ts";

const link = "text-accent underline underline-offset-4";

export interface RepoChoice {
  readonly repo: string;
  readonly private: boolean;
  readonly default_branch?: string;
}

export function RepositoryField({
  onPicked,
}: {
  /** Called when a listed repository is chosen, so the form can prefill the project name. */
  onPicked?: (choice: RepoChoice) => void;
}) {
  const listId = useId();
  const app = useOperation("github.repositories", {}).data;
  const offered = app && app.repositories.length > 0 ? app.repositories : undefined;
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<string>();

  const filtered = useMemo(() => {
    if (!offered) return [];
    const needle = query.trim().toLowerCase();
    if (!needle) return offered.slice(0, 40);
    return offered.filter((r) => r.repo.toLowerCase().includes(needle)).slice(0, 40);
  }, [offered, query]);

  const description = !app ? undefined : offered ? (
    <>
      Search the repositories Weft&apos;s GitHub App reads, or type owner/name.{" "}
      <a href={app.install_url} className={link}>
        Install it on more
      </a>
    </>
  ) : (
    <>
      Private?{" "}
      <a href={app.install_url} className={link}>
        Install Weft&apos;s GitHub App
      </a>{" "}
      on it first.
    </>
  );

  if (!offered) {
    return (
      <TextField
        name="repo"
        label="GitHub repository"
        required
        autoComplete="off"
        placeholder="owner/name"
        hint="Say which repository to build, as owner/name."
        description={description}
      />
    );
  }

  return (
    <div className="grid min-w-0 content-start gap-1.5 sm:col-span-2">
      <TextField
        name="repo"
        label="GitHub repository"
        required
        autoComplete="off"
        placeholder="Search or type owner/name"
        value={query}
        onValueChange={(value) => {
          setQuery(value);
          setPicked(undefined);
        }}
        description={description}
        aria-controls={`${listId}-options`}
        aria-autocomplete="list"
      />
      <ul
        id={`${listId}-options`}
        role="listbox"
        aria-label="Repositories Weft can read"
        className="max-h-48 min-w-0 overflow-auto rounded-md border border-border bg-card"
      >
        {filtered.length === 0 ? (
          <li className="px-3 py-2 text-sm text-muted-foreground">No match — keep typing owner/name.</li>
        ) : (
          filtered.map((repo) => {
            const selected = picked === repo.repo || query === repo.repo;
            // role=option on the control itself: a role=option list item wrapping a button is nested-interactive.
            return (
              <li key={repo.repo} role="none">
                <Button
                  type="button"
                  role="option"
                  aria-selected={selected}
                  variant="ghost"
                  className={`flex h-auto w-full min-w-0 items-center justify-between gap-2 rounded-none px-3 py-2 text-left font-normal hover:bg-muted/60 ${
                    selected ? "bg-muted/40" : ""
                  }`}
                  onClick={() => {
                    setQuery(repo.repo);
                    setPicked(repo.repo);
                    onPicked?.(repo);
                  }}
                >
                  <span className="min-w-0 truncate font-mono text-sm">{repo.repo}</span>
                  <span className="flex shrink-0 flex-wrap items-center gap-1">
                    <Badge tone={repo.private ? "busy" : "neutral"}>{repo.private ? "private" : "public"}</Badge>
                    {repo.default_branch ? <Badge>{repo.default_branch}</Badge> : null}
                  </span>
                </Button>
              </li>
            );
          })
        )}
      </ul>
    </div>
  );
}
