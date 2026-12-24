"use client";

// The Settings tab's last line, in a box of its own: deleting the project, as `weft projects delete` does (decision
// 0193), after typing its name. Its deployments, variables, domains and the rest go with it, its apps stop within
// seconds, and its servers get their memory back. Once it is gone, the dashboard's list of projects opens, which says
// it was deleted.

import { call, type Project } from "@weft/sdk";
import { Confirm } from "@weft/ui";

import { leaveDeleted, tabStorage } from "./just-deleted.ts";
import { Setting } from "./setting.tsx";

export function DeleteProject({ project }: { project: Project }) {
  const name = project.name;
  const remove = async () => {
    leaveDeleted(tabStorage(), await call("projects.delete", { name }));
    window.location.assign("/");
  };
  return (
    <Setting
      label="Delete project"
      state="Its deployments, variables, domains and the rest go with it, and its apps stop. This cannot be undone."
      action={
        <Confirm
          verb="Delete"
          subject={name}
          title={`Delete ${name}?`}
          consequence={`${name}'s deployments, variables, custom domains, logs and the rest are deleted, its apps stop within seconds, and its servers get their memory back. Builds, caches and files it kept in a bucket of the team's own stay there. This cannot be undone.`}
          action={remove}
        />
      }
    />
  );
}
