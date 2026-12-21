"use client";

// The repository a new project builds. When Weft's GitHub App reads repositories for the team, they are shown as a
// searchable list (private/public, default branch) the person can pick; typing still filters, and a free-text
// owner/name remains valid. A team it reads nothing for yet is told how a private repository gets read (decision 0045).
// Rows use Button with ! overrides on every breakpoint: Button's base justify-center/items-center/shrink-0 win CSS
// source order and centre the name in the full-width listbox (WEF-83). owner/name is flush left (ellipsis when
// narrow); badges stay flush right; dividers separate rows.

import { Badge, Button, TextField, cx } from "@weft/ui";
import { useId, useMemo, useState } from "react";

import { repoParts } from "./repo-parts.ts";
import { useOperation } from "./use-operation.ts";

const link = "text-accent underline underline-offset-4";

/** Full-width list row: ! beats Button's inline-flex / justify-center / items-center / h-10 (CSS source order). */
const rowClass = cx(
  "!flex !h-auto w-full !min-w-0 !shrink !items-center !justify-between !gap-3 !rounded-none",
  "!px-3.5 !py-2.5 text-left !font-normal hover:bg-muted/60",
);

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
          <li className="px-3.5 py-2.5 text-sm text-muted-foreground">No match — keep typing owner/name.</li>
        ) : (
          filtered.map((repo) => {
            const selected = picked === repo.repo || query === repo.repo;
            const { owner, name } = repoParts(repo.repo);
            // role=option on the control itself: a role=option list item wrapping a button is nested-interactive.
            return (
              <li key={repo.repo} role="none" className="border-b border-border last:border-b-0">
                <Button
                  type="button"
                  role="option"
                  aria-selected={selected}
                  title={repo.repo}
                  variant="ghost"
                  className={cx(rowClass, selected && "bg-accent/10")}
                  onClick={() => {
                    setQuery(repo.repo);
                    setPicked(repo.repo);
                    onPicked?.(repo);
                  }}
                >
                  {/* owner/ and name stay adjacent so accessible name and hasText still read owner/name. */}
                  <span
                    data-repo-path
                    className="min-w-0 flex-1 overflow-hidden text-ellipsis whitespace-nowrap font-mono text-sm"
                  >
                    {owner ? (
                      <span data-repo-owner className="text-muted-foreground">
                        {owner}/
                      </span>
                    ) : null}
                    <span data-repo-name className="font-medium text-foreground">
                      {name}
                    </span>
                  </span>
                  <span data-repo-badges className="inline-flex shrink-0 items-center gap-1.5">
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
