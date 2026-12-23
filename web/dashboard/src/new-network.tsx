"use client";

// The form that makes a private network (decision 0167), behind the Networks page's "New network" button.

import { call } from "@weft/sdk";

import { NameCreateForm } from "./name-create-form.tsx";
import type { Done } from "./reveal.tsx";

export function NewNetwork({ onMade, done }: { onMade: () => void; done: Done }) {
  return (
    <NameCreateForm
      ariaLabel="Make a network"
      placeholder="shop"
      submitLabel="Make network"
      pendingLabel="Making…"
      done={done}
      create={async (name) => {
        await call("networks.create", { name });
        onMade();
        return `Made the network ${name}: put projects in it below.`;
      }}
    />
  );
}
