"use client";

// What someone signed in and on no team is shown in place of a page.

import { JOIN_URL } from "@weft/sdk";
import { buttonClass, Card, Words } from "@weft/ui";

/** Someone signed in and on no team: how to be on one, or the way to answer a team that asked them. */
export function OnNoTeam({ message }: { message: string }) {
  if (message.includes(JOIN_URL)) {
    return (
      <Card className="mx-auto max-w-lg" title="You are asked onto a team">
        <p className="text-sm">
          Say yes to it, or start a team of your own: either way, you say before anything is made.
        </p>
        <a href={JOIN_URL} className={`${buttonClass("primary")} mt-4`}>
          See who asked
        </a>
      </Card>
    );
  }
  return (
    <Card className="mx-auto max-w-lg" title="You are not on a team yet">
      <p className="text-sm">
        <Words text={message} />
      </p>
      <p className="mt-2 text-sm text-muted-foreground">
        Once you are added, reload this page. Each team has its own servers; nothing is shared between teams.
      </p>
    </Card>
  );
}
