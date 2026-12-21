// Request and response shapes for POST /api/tools/vercel-savings, shared by the handler, the widget
// and llms.txt so the contract stays one place.

/** What a caller may send. Every field is optional in JSON so validation can name what is missing. */
export interface VercelSavingsInput {
  team_seats: number;
  monthly_bandwidth_gb: number;
  /** Fluid provisioned memory GB-hours in the month (0 when omitted). */
  function_gb_hours?: number;
  /** Function invocations in the month (0 when omitted). */
  function_invocations?: number;
  /** Image Optimization transformations in the month (0 when omitted). */
  image_optimizations?: number;
  /** Build minutes in the month (0 when omitted). */
  build_minutes?: number;
  /** When set, skips the droplet sizing heuristic and uses this server count. */
  server_count?: number;
}

export interface MoneyLine {
  label: string;
  amount_usd: number;
}

export interface VercelBreakdown {
  seats_usd: number;
  bandwidth_usd: number;
  compute_usd: number;
  images_usd: number;
  builds_usd: number;
  usage_credit_applied_usd: number;
  total_usd: number;
  lines: MoneyLine[];
}

export interface WeftBreakdown {
  platform_usd: number;
  servers: number;
  droplet: {
    slug: string;
    count: number;
    unit_usd: number;
    total_usd: number;
    rationale: string;
  };
  total_usd: number;
  lines: MoneyLine[];
}

/** Input after validation: optional usage fields default to 0; server_count stays optional. */
export type NormalizedInput = {
  team_seats: number;
  monthly_bandwidth_gb: number;
  function_gb_hours: number;
  function_invocations: number;
  image_optimizations: number;
  build_minutes: number;
  server_count?: number;
};

export interface VercelSavingsResult {
  input: NormalizedInput;
  vercel: VercelBreakdown;
  weft: WeftBreakdown;
  savings: {
    monthly_usd: number;
    annual_usd: number;
    percent: number;
  };
  rates_note: string;
}

/** Hint body returned with HTTP 400 so agents and browsers know the schema. */
export const REQUEST_SCHEMA_HINT = {
  type: "object",
  required: ["team_seats", "monthly_bandwidth_gb"],
  properties: {
    team_seats: { type: "integer", minimum: 1, maximum: 10_000, description: "Vercel Pro deploying seats" },
    monthly_bandwidth_gb: {
      type: "number",
      minimum: 0,
      maximum: 10_000_000,
      description: "Fast Data Transfer in GB for the month",
    },
    function_gb_hours: {
      type: "number",
      minimum: 0,
      maximum: 10_000_000,
      description: "Fluid provisioned memory GB-hours",
    },
    function_invocations: {
      type: "integer",
      minimum: 0,
      maximum: 1_000_000_000_000,
      description: "Function invocations",
    },
    image_optimizations: {
      type: "integer",
      minimum: 0,
      maximum: 1_000_000_000,
      description: "Image Optimization transforms",
    },
    build_minutes: { type: "number", minimum: 0, maximum: 1_000_000, description: "Build execution minutes" },
    server_count: {
      type: "integer",
      minimum: 1,
      maximum: 10_000,
      description: "Optional override for recommended DigitalOcean droplet count",
    },
  },
} as const;

export type ToolSource = "agent-api" | "web-widget";
