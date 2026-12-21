// Public surface of the Vercel → Weft savings calculator widget (API lives on weft-control-plane).

export { calculateVercelSavings, recommendServers } from "./calculate.ts";
export { REQUEST_SCHEMA_HINT } from "./schema.ts";
export type { NormalizedInput, VercelSavingsResult } from "./schema.ts";
