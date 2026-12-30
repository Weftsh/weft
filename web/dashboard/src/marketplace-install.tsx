"use client";

// The form that installs an app of the catalog as a service on one of the team's servers (decision 0214): a name, and the
// server where there is more than one that can run it. Loaded as it is opened (`marketplace-catalog.tsx`), as most visits
// to the marketplace install nothing.

import { call, type MarketplaceCatalogItem } from "@weft/sdk";
import { SelectField } from "@weft/ui";

import { useAnswered } from "./current.tsx";
import { installing, ON_ONE_SERVER, runsServices, serverWords } from "./marketplace-words.ts";
import { NameCreateForm } from "./name-create-form.tsx";
import type { Done } from "./reveal.tsx";
import { useOperation } from "./use-operation.ts";

export function InstallForm({
  app,
  onInstalled,
  done,
}: {
  app: MarketplaceCatalogItem;
  onInstalled: () => void;
  done: Done;
}) {
  const servers = useOperation("servers.list", {}, undefined, { drawn: false });
  const known = useAnswered("servers.list");
  // Whether there is a choice to make is known only then. Refused, the choice is left to Weft, which needs no list.
  if (!known && !servers.error) {
    return (
      <p aria-busy="true" className="text-sm text-muted-foreground">
        Loading the team&apos;s servers…
      </p>
    );
  }
  const able = known ? (servers.last?.data ?? []).filter(runsServices) : [];
  const [only] = able.length === 1 ? able : [];
  return (
    <div className="grid gap-3">
      {only ? (
        <p className="text-sm text-muted-foreground">
          It goes on <span className="font-mono text-foreground">{serverWords(only)}</span>, the one server that can run
          it.
        </p>
      ) : null}
      <p className="text-sm text-muted-foreground">{ON_ONE_SERVER}</p>
      <NameCreateForm
        ariaLabel={`Install ${app.name}`}
        placeholder="shop-db"
        submitLabel="Install it"
        pendingLabel="Installing…"
        data-agent-confirm={installing(app)}
        done={done}
        create={async (name, form) => {
          const server = only?.id ?? (String(form.get("server") ?? "") || undefined);
          await call("marketplace.provision", { template: app.id, name, server });
          onInstalled();
          return `${name} is under "Your services" now, where its card says how far it is.`;
        }}
      >
        {only ? null : (
          <div className="min-w-0 flex-1 basis-full sm:max-w-xs sm:basis-0">
            <SelectField
              name="server"
              label="Server"
              options={[
                { value: "", label: "The one with the most room" },
                ...able.map((server) => ({ value: server.id, label: serverWords(server) })),
              ]}
            />
          </div>
        )}
      </NameCreateForm>
    </div>
  );
}
