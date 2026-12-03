"use client";

// A project's Access tab: who may open its previews, whether production asks for sign-in too, links that open a
// preview for someone without GitHub, and tokens that open them from CI, as `weft access`, `weft share` and `weft
// bypass` do (decisions 0019 and 0020).

import type { Project } from "@weft/sdk";
import { Notice } from "@weft/ui";

import { AccessWho } from "./access-who.tsx";
import { BypassTokens } from "./bypass-tokens.tsx";
import { Loading } from "./loading.tsx";
import { ProtectProduction } from "./protect-production.tsx";
import { ShareLink } from "./share-link.tsx";
import { useOperation } from "./use-operation.ts";

export function Access({ project }: { project: Project }) {
  const access = useOperation("access.show", { name: project.name });
  if (access.error) return <Notice tone="error">{access.error.message}</Notice>;
  if (!access.data) return <Loading />;
  const policy = access.data;
  return (
    <div className="grid gap-6">
      <AccessWho name={project.name} allowed={policy.allowed} onChanged={access.reload} />
      <ProtectProduction name={project.name} protect={policy.protect_production} onChanged={access.reload} />
      <ShareLink name={project.name} open={policy.allowed.includes("share-links")} onChanged={access.reload} />
      <BypassTokens name={project.name} />
    </div>
  );
}
