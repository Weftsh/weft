// A project's own build settings in the words its Settings tab and the import's report use (decision 0098), as the
// CLI says them: each is used where the repository's vercel.json leaves the same setting unset, and the framework
// Weft finds fills the rest. The tab's form sends all four to `projects.update`, an empty one clearing it.

import type { ProjectBuild } from "@weft/sdk";

/** The four settings, in the order the API and the CLI list them, with the words each goes by. */
export const BUILD_SETTINGS = [
  { key: "install_command", label: "Install command", words: "install command", placeholder: "npm install" },
  { key: "build_command", label: "Build command", words: "build command", placeholder: "npm run build" },
  { key: "output_directory", label: "Output directory", words: "output directory", placeholder: "dist" },
  { key: "dev_command", label: "Development command", words: "development command", placeholder: "npm run dev" },
] as const satisfies readonly { key: keyof ProjectBuild; label: string; words: string; placeholder: string }[];

/** "build command `npm run build:site`, output directory `public`": the ones it sets; empty when none. */
export function setSettings(build: ProjectBuild | undefined): string {
  return BUILD_SETTINGS.flatMap(({ key, words }) => (build?.[key] ? [`${words} \`${build[key]}\``] : [])).join(", ");
}

/** The tab's line: what a build runs, and where each part of it comes from. */
export function buildsWith(build: ProjectBuild | undefined): string {
  const own = setSettings(build);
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
