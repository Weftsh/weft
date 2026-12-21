// Best-effort PostHog capture for the tools API. Failures are logged and never fail the response.

import type { ToolSource } from "./schema.ts";

const KEY_SHAPE = /^phc_[A-Za-z0-9]{40,}$/;

export interface ToolTelemetry {
  source: ToolSource;
  user_agent: string;
  team_seats: number;
  monthly_bandwidth_gb: number;
  savings_monthly_usd: number;
}

/** Read PostHog settings from the process environment (baked or runtime). */
export function posthogConfig(env: NodeJS.ProcessEnv = process.env): { key: string; host: string } | undefined {
  const key = env.PUBLIC_POSTHOG_KEY || env.POSTHOG_KEY || "";
  if (!KEY_SHAPE.test(key)) return undefined;
  const host = (env.PUBLIC_POSTHOG_HOST || env.POSTHOG_HOST || "https://us.i.posthog.com").replace(/\/$/, "");
  return { key, host };
}

function warnTrack(error: unknown): void {
  console.warn("weft_tool_vercel_savings tracking failed:", error);
}

/** Send `weft_tool_vercel_savings` when PostHog is configured. Resolves even when tracking fails. */
export function trackVercelSavings(
  event: ToolTelemetry,
  fetchImpl: typeof fetch = fetch,
  env: NodeJS.ProcessEnv = process.env,
): Promise<void> {
  const config = posthogConfig(env);
  if (!config) return Promise.resolve();
  return fetchImpl(`${config.host}/i/v0/e/`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      api_key: config.key,
      event: "weft_tool_vercel_savings",
      distinct_id: `tool:${event.source}`,
      properties: {
        source: event.source,
        user_agent: event.user_agent.slice(0, 512),
        team_seats: event.team_seats,
        monthly_bandwidth_gb: event.monthly_bandwidth_gb,
        savings_monthly_usd: event.savings_monthly_usd,
        product: "weft",
        $lib: "weft-site-tools",
      },
    }),
  }).then(
    (response) => {
      if (!response.ok) warnTrack(`HTTP ${response.status}`);
    },
    (error: unknown) => {
      warnTrack(error);
    },
  );
}
