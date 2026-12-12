"use client";

// The Settings tab's row for production's own key, `WEFT_TOKEN` (decision 0187), as `weft app-key show` and `weft
// app-key rotate` say it: when it was last rotated and by whom, and whether production's app holds the key now in
// use; never the key itself. Rotating it, for a key that leaked, is confirmed by typing the project's name: the old key
// is refused at once, and production is deployed again so its app is given the new one.

import { call, type Project } from "@weft/sdk";
import { Confirm, Notice, Words } from "@weft/ui";
import { useState } from "react";

import { afterRotation, keyStanding } from "./app-key-words.ts";
import { Setting } from "./setting.tsx";
import { useOperation } from "./use-operation.ts";

export function ProductionKey({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const name = project.name;
  const key = useOperation("app_key.get", { name });
  const [said, setSaid] = useState<string>();
  const rotate = async () => {
    const rotated = await call("app_key.rotate", { name });
    setSaid(afterRotation(rotated));
    key.reload();
    // Production's deployments show the deploy the rotation started.
    onChanged();
  };
  return (
    <Setting
      label="Production key"
      state={
        <div className="grid gap-2">
          {key.data ? <Words text={keyStanding(key.data)} /> : <span>{key.error?.message}</span>}
          {said ? <Notice>{said}</Notice> : null}
        </div>
      }
      action={
        <Confirm
          verb="Rotate"
          subject={name}
          title={`Rotate ${name}'s production key?`}
          consequence={`The key ${name}'s production app was given as WEFT_TOKEN is refused at once, and production is deployed again so its app is given a new one. Until that deploy is live, its app queues no job and keeps no blob. Previews keep their keys.`}
          action={rotate}
        />
      }
    />
  );
}
