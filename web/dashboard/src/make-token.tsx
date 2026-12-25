"use client";

// A token for an agent, made by the person's own CLI: the form writes the `weft tokens create` that makes it, and the
// token is shown in the terminal, never here. A page is refused making one (decision 0042), so it could not be made to
// make one either. The project is picked from the team's own, so a token is never made for a name mistyped.

import { Command, SelectField, TextField, CheckboxField } from "@weft/ui";
import { useState } from "react";

import { Advanced } from "./advanced.tsx";
import { DEFAULT_DAYS, makeCommand, wrongDays, wrongName } from "./token-words.ts";
import { useOperation } from "./use-operation.ts";

export function MakeToken() {
  const [name, setName] = useState("");
  const [project, setProject] = useState("");
  const [days, setDays] = useState(DEFAULT_DAYS);
  const [production, setProduction] = useState(false);
  const projects = useOperation("projects.list", {}, undefined, { drawn: false }).data ?? [];
  const daysError = wrongDays(days);
  const command = makeCommand({ name, project, days, production });

  return (
    // Nothing is sent: Enter in a field leaves the page as it is.
    <form onSubmit={(event) => event.preventDefault()} aria-label="Make a token for an agent" className="grid gap-4">
      <div className="grid gap-3 sm:grid-cols-2">
        <TextField
          name="name"
          label="Name"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="claude"
          hint="Say what the agent is called."
          value={name}
          onValueChange={setName}
          error={wrongName(name)}
        />
        <SelectField
          name="project"
          label="Project"
          required
          placeholder="Pick one"
          options={projects.map((each) => ({ value: each.name, label: each.name }))}
          hint="Pick the project it reaches."
          value={project}
          onChange={setProject}
        />
      </div>
      <Advanced defaults="it stops in 30 days" wrong={daysError !== undefined}>
        <TextField
          name="days"
          label="Days"
          inputMode="numeric"
          value={days}
          onValueChange={setDays}
          error={daysError}
        />
      </Advanced>
      <CheckboxField name="production" value="yes" label="Production too" onCheckedChange={setProduction} />
      {command ? (
        <Command
          caption="Run this where you ran `weft login`. The token is shown there, once."
          text={command}
          what={`the command that makes ${name.trim()}`}
        />
      ) : null}
    </form>
  );
}
