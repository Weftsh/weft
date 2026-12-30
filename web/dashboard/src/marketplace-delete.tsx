"use client";

// Deleting a service of the marketplace (decision 0214): its last row on the card, and the dialog that asks for its name.
// It is backed up one last time first, unless somebody ticks the box to do without. What is lost then is the API's to say
// (its dry run), and until it has, the button stays shut.

import { call, type MarketplaceService } from "@weft/sdk";
import { CheckboxField, Confirm } from "@weft/ui";
import { useRef, useState } from "react";

import { asApiError } from "./api-error.ts";
import { deleting, neverRan } from "./marketplace-words.ts";

/** What the dialog says is lost without a last backup, and whether that is what the API said. */
interface Without {
  readonly words: string;
  readonly known: boolean;
}

const READING: Without = { words: "Reading what is lost without a last backup…", known: false };

function notRead(why: string): Without {
  const words = `What is lost without a last backup could not be read: ${why.replace(/\.$/, "")}.`;
  return { words: `${words} Untick the box to go on, or to try again.`, known: false };
}

/** Deletes `service`, or in a dry run only says what that would do: the one place that sends it. */
const remove = (service: string, how: { readonly without_backup?: true; readonly dry_run?: true }) =>
  call("marketplace.delete", { service, ...how });

async function lostWithout(service: string): Promise<Without> {
  try {
    const { loses } = await remove(service, { without_backup: true, dry_run: true });
    return loses ? { words: loses, known: true } : notRead("the answer does not say");
  } catch (thrown) {
    return notRead(asApiError(thrown).message);
  }
}

export function DeleteService({ service, onChanged }: { service: MarketplaceService; onChanged: () => void }) {
  /** Given while the box is ticked. */
  const [without, setWithout] = useState<Without>();
  /** Counts each tick and untick, so that an answer to an earlier one is dropped. */
  const ticks = useRef(0);
  async function tick(ticked: boolean) {
    ticks.current += 1;
    const mine = ticks.current;
    setWithout(ticked ? READING : undefined);
    if (!ticked) return;
    const lost = await lostWithout(service.name);
    if (mine === ticks.current) setWithout(lost);
  }
  return (
    <li className="flex items-center justify-between gap-3 px-4 py-3">
      <p className="min-w-0 text-sm text-muted-foreground">Deleting it takes everything it holds with it.</p>
      <Confirm
        verb="Delete"
        subject={service.name}
        title={`Delete ${service.name}?`}
        consequence={deleting(service, without?.words)}
        choice={
          neverRan(service) ? null : (
            <CheckboxField
              name="without_backup"
              value="yes"
              label="Delete it without a last backup"
              onCheckedChange={(ticked) => void tick(ticked)}
            />
          )
        }
        held={without !== undefined && !without.known}
        // The box is drawn anew, and not ticked, each time the dialog opens.
        onOpenChange={() => void tick(false)}
        action={async () => {
          await remove(service.name, without ? { without_backup: true } : {});
          onChanged();
        }}
      />
    </li>
  );
}
