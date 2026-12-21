// A project's own build settings in the words its Settings tab and the import's report use (decision 0098), as the
// CLI says them: each is used where the repository's vercel.json leaves the same setting unset, and the framework
// Weft finds fills the rest. A custom `dockerfile_path` builds that relative Dockerfile with Buildah; `none` skips
// root `Dockerfile` detection and uses native framework detection. A `node_version` overrides repo Node pins.

import type { ProjectBuild } from "@weft/sdk";

/** The four framework/command settings, in the order the API and the CLI list them, with the words each goes by. */
export const BUILD_SETTINGS = [
  { key: "install_command", label: "Install command", words: "install command", placeholder: "npm install" },
  { key: "build_command", label: "Build command", words: "build command", placeholder: "npm run build" },
  { key: "output_directory", label: "Output directory", words: "output directory", placeholder: "dist" },
  { key: "dev_command", label: "Development command", words: "development command", placeholder: "npm run dev" },
] as const satisfies readonly { key: keyof ProjectBuild; label: string; words: string; placeholder: string }[];

/** The Dockerfile mode a project's `dockerfile_path` represents in the Build settings form. */
export type DockerfileMode = "auto" | "custom" | "none";

/** The Node version mode a project's `node_version` represents in the Build settings form. */
export type NodeMode = "auto" | "override";

export function dockerfileModeOf(build: ProjectBuild | undefined): DockerfileMode {
  const path = build?.dockerfile_path;
  if (!path) return "auto";
  if (path === "none") return "none";
  return "custom";
}

export function nodeModeOf(build: ProjectBuild | undefined): NodeMode {
  return build?.node_version ? "override" : "auto";
}

function dockerfileWords(build: ProjectBuild | undefined): string | undefined {
  const path = build?.dockerfile_path;
  if (!path) return undefined;
  if (path === "none") return "native builder (root Dockerfile skipped)";
  return `Dockerfile \`${path}\``;
}

function nodeWords(build: ProjectBuild | undefined): string | undefined {
  const version = build?.node_version;
  return version ? `Node \`${version}\`` : undefined;
}

/** "build command `npm run build:site`, output directory `public`": the ones it sets; empty when none. */
export function setSettings(build: ProjectBuild | undefined): string {
  const parts = BUILD_SETTINGS.flatMap(({ key, words }) => (build?.[key] ? [`${words} \`${build[key]}\``] : []));
  const dockerfile = dockerfileWords(build);
  if (dockerfile) parts.push(dockerfile);
  const node = nodeWords(build);
  if (node) parts.push(node);
  return parts.join(", ");
}

/** The tab's line: what a build runs, and where each part of it comes from. */
export function buildsWith(build: ProjectBuild | undefined): string {
  const path = build?.dockerfile_path;
  if (path && path !== "none") {
    return `Buildah using \`${path}\` with the project's directory as build context. Each deployment lists what it read and did not apply.`;
  }
  const own = setSettings(build);
  if (path === "none") {
    const commands = BUILD_SETTINGS.flatMap(({ key, words }) =>
      build?.[key] ? [`${words} \`${build[key]}\``] : [],
    ).join(", ");
    const node = nodeWords(build);
    const extras = [commands, node].filter(Boolean).join(", ");
    return extras
      ? `Native framework detection (root \`Dockerfile\` skipped), with its own ${extras}. Each deployment lists what it did not use.`
      : "Native framework detection (root `Dockerfile` skipped), using `vercel.json`, a `Procfile`, or the framework Weft finds there.";
  }
  if (!own) {
    return "`vercel.json` in that folder, a `Procfile` for long-running processes, or else the framework Weft finds there, as on Vercel. Each deployment lists what it read and did not apply.";
  }
  return `Its own ${own}, where \`vercel.json\` does not set the same; the framework Weft finds fills the rest. Each deployment lists what it did not use.`;
}

/** What the tab says once the settings are kept, as the API kept them. */
export function savedBuild(project: string, build: ProjectBuild | undefined): string {
  return setSettings(build)
    ? `Saved: the next build of ${project} uses its own ${setSettings(build)}.`
    : `Saved: the next build of ${project} runs what its repository or framework says.`;
}

/** The import's line for the settings it carried from Vercel's dashboard; none when it carried none. */
export function carriedBuild(build: ProjectBuild | undefined): string | undefined {
  const own = setSettings(build);
  return own ? `Carried the build settings made on Vercel's dashboard: ${own}.` : undefined;
}
