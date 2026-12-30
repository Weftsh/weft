// How much memory a project's apps get, in the words its Settings tab uses (decision 0257), and what the tab's fields
// send to `projects.update`. Each environment is Weft's default or a number of megabytes, from its next deploy.

import type { AppMemory, Memory } from "@weft/sdk";

export type Environment = keyof Memory;

/** What `default` comes to, in megabytes: what an empty field stands for. */
export const WEFTS_MEMORY = { production: 512, previews: 256 } as const satisfies Record<Environment, number>;

const THEIR = { production: "its", previews: "their" } as const satisfies Record<Environment, string>;

function stands(environment: Environment, { next_deploy_mb: next, now_mb: now }: AppMemory): string {
  const later = now === undefined || now === next ? "" : ` from ${THEIR[environment]} next deploy (${now} MB now)`;
  return `${environment} ${next} MB${later}`;
}

/** The tab's line: "Production 128 MB from its next deploy (512 MB now), previews 256 MB". */
export function memoryLine({ production, previews }: Memory): string {
  return `P${stands("production", production).slice(1)}, ${stands("previews", previews)}`;
}

function olderAgent({ older_agent: server, older_agent_mb: there }: AppMemory): string | undefined {
  if (server === undefined) return undefined;
  // One that production is spread to, beside its own server: the line above is its own server's.
  const whose = there === undefined ? `${server}'s agent` : `${server} serves production at ${there} MB, as its agent`;
  return `${whose} is from before memory settings. Update it, then deploy.`;
}

/** What to do about each server that holds an app to Weft's default whatever the project says, as the CLI words it, each on a line of its own. */
export function olderAgents({ production, previews }: Memory): string | undefined {
  const said = new Set([olderAgent(production), olderAgent(previews)].filter((words) => words !== undefined));
  return said.size === 0 ? undefined : [...said].join("\n");
}

/** What a field holds for a setting: the number, or nothing for Weft's default. */
export function typed(setting: string): string {
  return setting === "default" ? "" : setting;
}

/** What to send for a field: what it holds now, `default` once emptied, or nothing when it stands as it did. */
export function memoryChange(setting: string, field: string): string | undefined {
  const asked = field.trim() || "default";
  return asked === setting ? undefined : asked;
}

/** What the tab says when Save finds both fields as they were. */
export const NOTHING_CHANGED = "Nothing was changed, so nothing was saved.";

const deploy = ({ older_agent: server, older_agent_mb: there }: AppMemory) =>
  server === undefined || there !== undefined ? "next deploy" : `first deploy after ${server}'s agent is updated`;

/** What the tab says once `changed`, production first where both are, is kept. */
export function savedMemory(changed: readonly Environment[], memory: Memory): string {
  const kept = changed.map((environment) => {
    const app = memory[environment];
    const figure = app.setting === "default" ? WEFTS_MEMORY[environment] : app.setting;
    const gets = `${environment} ${environment === "production" ? "gets" : "get"} ${figure} MB`;
    return { figure, gets, own: `${gets} from ${THEIR[environment]} ${deploy(app)}`, deploy: deploy(app) };
  });
  const [production, previews] = kept;
  const said =
    production && previews && production.deploy === previews.deploy
      ? `${production.gets} and previews ${previews.figure} MB, each from the ${production.deploy}`
      : kept.map(({ own }) => own).join(", and ");
  return `Saved: ${said}. What runs now is not restarted.`;
}
