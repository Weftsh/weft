"use client";

// The team's members: who may sign in with GitHub, use the API and open its previews. Add one by GitHub login, or
// remove one after typing it, as `weft members add` and `weft members remove` do; a removed member's tokens and
// sessions stop on their next request. Adding one carries `data-agent-confirm`, as every button here that gives
// someone or something access does: a browser agent leaves it to a person (decision 0042).

import { call, type Member } from "@weft/sdk";
import { Badge, Button, Card, Confirm, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { Reveal } from "./reveal.tsx";
import { asApiError, useOperation } from "./use-operation.ts";
import { ago, at } from "./when.ts";

function AddMember({ onAdded }: { onAdded: () => void }) {
  const [error, setError] = useState<string>();
  const [added, setAdded] = useState<string>();
  const [pending, setPending] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const login = String(new FormData(form).get("login") ?? "").trim();
    setError(undefined);
    setAdded(undefined);
    setPending(true);
    try {
      const answer = await call("members.add", { login });
      form.reset();
      // The CLI's words, so both say the same.
      setAdded(
        answer.join_at
          ? `${answer.login} ${answer.added ? "is asked" : "has been asked, and has not said yes yet,"} onto your team: they are on it once they say yes at ${answer.join_at}`
          : answer.added
            ? `Added ${answer.login}: they can sign in with GitHub, use the API and open previews.`
            : `${answer.login} is a member already.`,
      );
      onAdded();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Add a member" className="grid gap-3">
      <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start">
        <TextField
          name="login"
          label="GitHub login"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="monalisa"
          description="They sign in with GitHub, and see and change everything the team has."
          hint="Say whose GitHub login."
        />
        {/* Level with the input: its label is 20px tall, then a 6px gap. */}
        <div className="sm:pt-[26px]">
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm="Whoever has this GitHub login signs in, and sees and changes everything the team has."
          >
            {pending ? "Adding…" : "Add"}
          </Button>
        </div>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {added ? <Notice>{added}</Notice> : null}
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
          <AddMember onAdded={list.reload} />
        </Card>
      </Reveal>
      {list.error ? <Notice tone="error">{list.error.message}</Notice> : null}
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
