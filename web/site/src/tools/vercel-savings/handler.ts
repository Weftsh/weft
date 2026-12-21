// HTTP handler for POST /api/tools/vercel-savings: CORS, validation, rate limit, calculation, telemetry.

import { calculateVercelSavings } from "./calculate.ts";
import { IpRateLimiter, vercelSavingsLimiter } from "./rate-limit.ts";
import { REQUEST_SCHEMA_HINT, type ToolSource } from "./schema.ts";
import { trackVercelSavings } from "./telemetry.ts";
import { validateVercelSavingsInput } from "./validate.ts";

const PATH = "/api/tools/vercel-savings";
const MAX_BODY_BYTES = 8_192;

const CORS: Record<string, string> = {
  "access-control-allow-origin": "*",
  "access-control-allow-methods": "POST, OPTIONS",
  "access-control-allow-headers": "content-type, x-weft-tool-source",
  "access-control-max-age": "86400",
};

function json(status: number, body: unknown, extra: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type": "application/json; charset=utf-8",
      ...CORS,
      ...extra,
    },
  });
}

/** Derive the telemetry source: web widget marker, else agent-api for direct callers. */
export function toolSource(request: Request): ToolSource {
  const header = request.headers.get("x-weft-tool-source")?.trim().toLowerCase();
  if (header === "web-widget") return "web-widget";
  if (header === "agent-api") return "agent-api";
  // The widget also sends this query so a simple browser fetch without custom headers still tags itself.
  try {
    const url = new URL(request.url);
    if (url.searchParams.get("source") === "web-widget") return "web-widget";
  } catch {
    // ignore bad URLs
  }
  return "agent-api";
}

/** Best-effort client IP for rate limiting (proxy headers first, else a shared bucket). */
export function clientIp(request: Request): string {
  const forwarded = request.headers.get("x-forwarded-for");
  if (forwarded) {
    const first = forwarded.split(",")[0]?.trim();
    if (first) return first;
  }
  const real = request.headers.get("x-real-ip")?.trim();
  if (real) return real;
  return "unknown";
}

export interface HandlerOptions {
  limiter?: IpRateLimiter;
  /** Injected for tests; defaults to the shared PostHog track. */
  track?: typeof trackVercelSavings;
  now?: () => number;
}

/** Handle one request for the vercel-savings tool (POST or CORS preflight). */
export async function handleVercelSavings(request: Request, options: HandlerOptions = {}): Promise<Response> {
  if (request.method === "OPTIONS") {
    return new Response(null, { status: 204, headers: CORS });
  }
  if (request.method !== "POST") {
    return json(405, { error: "Method not allowed. Use POST.", path: PATH }, { allow: "POST, OPTIONS" });
  }

  const limiter = options.limiter ?? vercelSavingsLimiter;
  const now = options.now?.() ?? Date.now();
  const limited = limiter.take(clientIp(request), now);
  if (!limited.allowed) {
    return json(
      429,
      { error: "Too many requests. Retry after the Retry-After seconds.", code: "rate_limited" },
      {
        "retry-after": String(limited.retryAfterSeconds),
        "x-ratelimit-limit": String(limited.limit),
        "x-ratelimit-remaining": "0",
      },
    );
  }

  const length = Number(request.headers.get("content-length") ?? "0");
  if (Number.isFinite(length) && length > MAX_BODY_BYTES) {
    return json(413, { error: `Body must be at most ${MAX_BODY_BYTES} bytes.` });
  }

  let parsed: unknown;
  try {
    const text = await request.text();
    if (new TextEncoder().encode(text).length > MAX_BODY_BYTES) {
      return json(413, { error: `Body must be at most ${MAX_BODY_BYTES} bytes.` });
    }
    parsed = text.length === 0 ? {} : JSON.parse(text);
  } catch {
    return json(400, {
      error: "Body must be valid JSON.",
      schema: REQUEST_SCHEMA_HINT,
    });
  }

  const validated = validateVercelSavingsInput(parsed);
  if ("error" in validated) {
    return json(400, validated);
  }

  const result = calculateVercelSavings(validated);
  const source = toolSource(request);
  const userAgent = request.headers.get("user-agent") ?? "";
  const track = options.track ?? trackVercelSavings;
  // Do not await telemetry in the happy path beyond a microtask-friendly call; still await so tests can stub it.
  await track({
    source,
    user_agent: userAgent,
    team_seats: validated.team_seats,
    monthly_bandwidth_gb: validated.monthly_bandwidth_gb,
    savings_monthly_usd: result.savings.monthly_usd,
  });

  return json(
    200,
    { ...result, source },
    {
      "x-ratelimit-limit": String(limited.limit),
      "x-ratelimit-remaining": String(limited.remaining),
      "cache-control": "no-store",
    },
  );
}
