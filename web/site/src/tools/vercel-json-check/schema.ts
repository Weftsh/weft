// Request and response shapes for POST /api/tools/vercel-json-check.

import type { ToolSource } from "../common/http.ts";

export type { ToolSource };

export type CompatibilityGrade = "A" | "B" | "C" | "D" | "F";

export interface FeatureNote {
  /** Schema path only (e.g. `regions`, `functions.api/*.js.memory`). Never a value. */
  path: string;
  message: string;
  /** Present for mapped features: how Weft covers the same need. */
  weft?: string;
}

export interface CompatibilityReport {
  supported: FeatureNote[];
  mapped: FeatureNote[];
  warnings: FeatureNote[];
  unsupported: FeatureNote[];
  fatal: FeatureNote | null;
  grade: CompatibilityGrade;
  summary: string;
  counts: {
    supported: number;
    mapped: number;
    warnings: number;
    unsupported: number;
  };
}

export interface VercelJsonCheckResult extends CompatibilityReport {
  source: ToolSource;
}

/** Hint body returned with HTTP 400 so agents and browsers know the schema. */
export const REQUEST_SCHEMA_HINT = {
  type: "object",
  description:
    "Pass a vercel.json object as `vercel_json`, or the whole body as the vercel.json object. A raw JSON string in `vercel_json` is also accepted.",
  properties: {
    vercel_json: {
      description: "A vercel.json object, or a JSON string of one",
      oneOf: [{ type: "object" }, { type: "string" }],
    },
  },
  examples: [
    {
      vercel_json: {
        rewrites: [{ source: "/(.*)", destination: "/index.html" }],
        headers: [{ source: "/(.*)", headers: [{ key: "X-Frame-Options", value: "DENY" }] }],
      },
    },
  ],
} as const;
