"use client";

// The repository a new project builds. The browser offers, as the person types, every repository Weft's GitHub App
// reads for the team, and the line under it says where to install the App on more; a team it reads nothing for yet
// is told how a private repository gets read (decision 0045). A control plane without the App shows the plain field.

import { TextField } from "@weft/ui";
import { useId } from "react";

import { useOperation } from "./use-operation.ts";

const link = "text-accent underline underline-offset-4";

export function RepositoryField() {
  const id = useId();
  const app = useOperation("github.repositories", {}).data;
  const offered = app && app.repositories.length > 0 ? app.repositories : undefined;
  const description = !app ? undefined : offered ? (
    <>
      The repositories Weft&apos;s GitHub App reads are offered as you type.{" "}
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
  return (
    <>
      <TextField
        name="repo"
        label="GitHub repository"
        required
        autoComplete="off"
        placeholder="owner/name"
        hint="Say which repository to build, as owner/name."
        description={description}
        {...(offered ? { list: id } : {})}
      />
      {offered ? (
        <datalist id={id}>
          {offered.map((r) => (
            <option key={r.repo} value={r.repo} label={r.private ? "private" : "public"} />
          ))}
        </datalist>
      ) : null}
    </>
  );
}
