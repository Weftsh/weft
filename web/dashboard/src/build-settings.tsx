"use client";

// A project's own build settings (decision 0098), including Buildah container build controls (custom Dockerfile path
// or native-builder opt-out), a Node version override, and framework/command overrides, as `weft projects update
// --dockerfile --node-version --install-command --build-command --output-directory --dev-command` sets them.
// Structured into Container build (Buildah), Runtime, and Framework & command overrides.

import { call, type Project } from "@weft/sdk";
import { Button, Notice, RadioField, TextField, type RadioOption } from "@weft/ui";
import { useState, type FormEvent } from "react";

import {
  BUILD_SETTINGS,
  dockerfileModeOf,
  nodeModeOf,
  savedBuild,
  type DockerfileMode,
  type NodeMode,
} from "./build-words.ts";
import { startsFrom } from "./current.tsx";
import { asApiError } from "./use-operation.ts";

const DOCKERFILE_MODES: readonly RadioOption[] = [
  { value: "auto", label: "Auto-detect" },
  { value: "custom", label: "Custom path" },
  { value: "none", label: "Native builder (skip Dockerfile)" },
];

const NODE_MODES: readonly RadioOption[] = [
  { value: "auto", label: "Auto-detect (Node 22 LTS)" },
  { value: "override", label: "Override" },
];

function Form({ project, onSaved }: { project: Project; onSaved: () => void }) {
  const [mode, setMode] = useState<DockerfileMode>(() => dockerfileModeOf(project.build));
  const [nodeMode, setNodeMode] = useState<NodeMode>(() => nodeModeOf(project.build));
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [pending, setPending] = useState(false);

  const initialCustomPath =
    project.build?.dockerfile_path && project.build.dockerfile_path !== "none" ? project.build.dockerfile_path : "";
  const initialNodeVersion = project.build?.node_version ?? "";

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const values = Object.fromEntries(BUILD_SETTINGS.map(({ key }) => [key, String(form.get(key) ?? "")]));
    const dockerfile_path =
      mode === "none" ? "none" : mode === "custom" ? String(form.get("dockerfile_path") ?? "") : "";
    const node_version = nodeMode === "override" ? String(form.get("node_version") ?? "") : "";
    setError(undefined);
    setSaved(undefined);
    setPending(true);
    try {
      const updated = await call("projects.update", {
        name: project.name,
        ...values,
        dockerfile_path,
        node_version,
      });
      setMode(dockerfileModeOf(updated.build));
      setNodeMode(nodeModeOf(updated.build));
      setSaved(savedBuild(project.name, updated.build));
      onSaved();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={submit} aria-label="Build settings" className="grid gap-4">
      <fieldset className="grid gap-3 rounded-md border border-border p-3">
        <legend className="px-1 text-xs font-medium uppercase tracking-wide text-muted-foreground">
          Container build (Buildah)
        </legend>
        <RadioField
          name="dockerfile_mode"
          label="Dockerfile"
          options={DOCKERFILE_MODES}
          defaultValue={mode}
          onChange={(value) => setMode(value as DockerfileMode)}
          disabled={pending}
        />
        {mode === "custom" ? (
          <TextField
            name="dockerfile_path"
            label="Dockerfile path"
            defaultValue={initialCustomPath}
            autoComplete="off"
            spellCheck={false}
            placeholder="ci_cd/Dockerfile"
          />
        ) : null}
        <p className="text-xs text-muted-foreground">
          {mode === "custom"
            ? "Relative path inside the project, built with the project's directory as build context."
            : mode === "none"
              ? "Skips any root Dockerfile and runs native framework auto-detection instead."
              : "Uses a root Dockerfile when present, or native framework detection otherwise."}
        </p>
      </fieldset>
      <fieldset className="grid gap-3 rounded-md border border-border p-3">
        <legend className="px-1 text-xs font-medium uppercase tracking-wide text-muted-foreground">Runtime</legend>
        <RadioField
          name="node_mode"
          label="Node.js version"
          options={NODE_MODES}
          defaultValue={nodeMode}
          onChange={(value) => setNodeMode(value as NodeMode)}
          disabled={pending}
        />
        {nodeMode === "override" ? (
          <TextField
            name="node_version"
            label="Node version"
            defaultValue={initialNodeVersion}
            autoComplete="off"
            spellCheck={false}
            placeholder="22.x"
          />
        ) : null}
        <p className="text-xs text-muted-foreground">
          {nodeMode === "override"
            ? "Wins over engines.node, .nvmrc and .node-version. Examples: 20, 22.x, 22.14.0, lts/*."
            : "Uses engines.node, else .nvmrc, else .node-version, else Node 22 LTS."}
        </p>
      </fieldset>
      <fieldset className="grid gap-3 rounded-md border border-border p-3">
        <legend className="px-1 text-xs font-medium uppercase tracking-wide text-muted-foreground">
          Framework &amp; command overrides
        </legend>
        <p className="text-sm text-muted-foreground">
          Leave one empty to use what the repository or its framework says.
        </p>
        <div className="grid gap-3 sm:grid-cols-2">
          {BUILD_SETTINGS.map(({ key, label, placeholder }) => (
            <TextField
              key={key}
              name={key}
              label={label}
              defaultValue={project.build?.[key] ?? ""}
              autoComplete="off"
              spellCheck={false}
              placeholder={placeholder}
            />
          ))}
        </div>
      </fieldset>
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          aria-label={pending ? "Saving… build settings" : "Save build settings"}
          data-agent-confirm={`${project.name}'s next build runs these commands, production's too.`}
        >
          {pending ? "Saving…" : "Save"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {saved ? <Notice>{saved}</Notice> : null}
    </form>
  );
}

export const BuildSettings = startsFrom("projects.get", Form);
