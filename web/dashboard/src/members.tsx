"use client";

// The team's members: who may sign in with GitHub, use the API and open its previews. Add one by GitHub login, or
// remove one after typing it, as `weft members add` and `weft members remove` do; a removed member's tokens and
// sessions stop on their next request. A session may not add one by itself: the form goes to a page of the control
// plane's, GitHub confirms who pressed the button, and the page after that says what came of it. Adding one carries
// `data-agent-confirm`, as every button here that gives someone or something access does: a browser agent leaves it to a
// person (decision 0042).

import { ADD_MEMBER_URL, call, type Member } from "@weft/sdk";
import { Badge, Button, Card, Confirm, Notice, TextField, Words } from "@weft/ui";
import { useState } from "react";

import { NotRead } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

/** A login that can exist, as `weft_domain::GitHubLogin` reads one, but for its length: the control plane says that. */
const LOGIN = "\\s*@*[A-Za-z0-9]+(-[A-Za-z0-9]+)*\\s*";

function AddMember() {
  return (
    <form method="post" action={ADD_MEMBER_URL} aria-label="Add a member" className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
        <TextField
          name="login"
          label="GitHub login"
          required
          pattern={LOGIN}
          autoComplete="off"
          spellCheck={false}
          placeholder="monalisa"
          description="They sign in with GitHub, and see and change everything the team has. GitHub asks you to confirm."
          hint="Say whose GitHub login: letters, digits and single hyphens."
        />
        {/* Level with the input: its label is 20px tall, then a 6px gap. */}
        <div className="sm:pt-[26px]">
          <Button
            type="submit"
            variant="primary"
            data-agent-confirm="Whoever has this GitHub login signs in, and sees and changes everything the team has."
          >
            Add
          </Button>
        </div>
      </div>
    </form>
  );
}

function Row({ member, me, onRemoved }: { member: Member; me: string | undefined; onRemoved: (said: string) => void }) {
  const isMe = member.login === me;
  const remove = async () => {
    const answer = await call("members.remove", { login: member.login });
    onRemoved(
      answer.removed
        ? `Removed ${answer.login}: their tokens and sessions stop working now.`
        : `${answer.login} was not a member.`,
    );
  };
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
      <div className="min-w-0">
        <p className="flex items-center gap-2 break-all font-mono text-sm">
          {member.login}
          {isMe ? <Badge>you</Badge> : null}
          {member.invited_by ? <Badge>not joined yet</Badge> : null}
        </p>
        <p className="text-xs text-muted-foreground">
          {member.invited_by ? `asked by ${member.invited_by}` : "added"}{" "}
          <span title={at(member.added_at)}>{ago(member.added_at)}</span>
        </p>
      </div>
      <Confirm
        verb="Remove"
        subject={member.login}
        title={`Remove ${member.login}?`}
        consequence={
          member.invited_by
            ? `${member.login} is not on the team yet, and can no longer say yes to it.`
            : isMe
              ? "You can no longer sign in to this team, and this browser is signed out of it on its next request."
              : `${member.login} can no longer sign in, use the API or open previews: their tokens and sessions stop now.`
        }
        action={remove}
      />
    </li>
  );
}

export function Members({ me }: { me: string | undefined }) {
  const list = useOperation("members.list", {});
  const [said, setSaid] = useState<string>();
  const members = list.data?.members;
  const removed = (words: string) => {
    setSaid(words);
    list.reload();
  };
  return (
    <section aria-labelledby="members-heading" className="grid gap-3">
      <Reveal
        heading={
          <h2 id="members-heading" className="text-base font-semibold">
            Members
          </h2>
        }
        action="Add a member"
        openAtFirst={members?.length === 0}
      >
        <Card>
          <AddMember />
        </Card>
      </Reveal>
      <NotRead read={list} what="the members" />
      {said ? <Notice>{said}</Notice> : null}
      {!list.data && !list.error ? (
        <p aria-busy="true" className="text-sm text-muted-foreground">
          Loading members…
        </p>
      ) : null}
      {members?.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          <Words text="No members yet. Add one by GitHub login above, or with `weft members add <login>`." />
        </p>
      ) : null}
      {members?.length ? (
        <ul aria-label="Members" className="divide-y divide-border rounded-lg border border-border bg-card">
          {members.map((member) => (
            <Row key={member.login} member={member} me={me} onRemoved={removed} />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
