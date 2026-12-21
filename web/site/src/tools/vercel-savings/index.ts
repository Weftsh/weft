// Public surface of the Vercel → Weft savings calculator: math, validation, HTTP handler.

export { calculateVercelSavings, recommendServers } from "./calculate.ts";
export { handleVercelSavings, toolSource, clientIp } from "./handler.ts";
export { IpRateLimiter, vercelSavingsLimiter } from "./rate-limit.ts";
export {
  REQUEST_SCHEMA_HINT,
  type NormalizedInput,
  type ToolSource,
  type VercelSavingsInput,
  type VercelSavingsResult,
} from "./schema.ts";
export { trackVercelSavings, posthogConfig } from "./telemetry.ts";
export { validateVercelSavingsInput } from "./validate.ts";
