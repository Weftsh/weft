// Validates POST /api/tools/vercel-savings JSON bodies into a NormalizedInput, or a 400 message with schema hints.

import type { NormalizedInput, VercelSavingsInput } from "./schema.ts";
import { REQUEST_SCHEMA_HINT } from "./schema.ts";

export interface ValidationFailure {
  error: string;
  schema: typeof REQUEST_SCHEMA_HINT;
  fields?: Record<string, string>;
}

type Bound = { min: number; max: number; integer?: boolean };

const FIELDS: Record<keyof VercelSavingsInput, Bound & { required?: boolean }> = {
  team_seats: { min: 1, max: 10_000, integer: true, required: true },
  monthly_bandwidth_gb: { min: 0, max: 10_000_000, required: true },
  function_gb_hours: { min: 0, max: 10_000_000 },
  function_invocations: { min: 0, max: 1_000_000_000_000, integer: true },
  image_optimizations: { min: 0, max: 1_000_000_000, integer: true },
  build_minutes: { min: 0, max: 1_000_000 },
  server_count: { min: 1, max: 10_000, integer: true },
};

function checkNumber(name: string, value: unknown, bound: Bound): string | undefined {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    return `${name} must be a finite number`;
  }
  if (bound.integer && !Number.isInteger(value)) {
    return `${name} must be an integer`;
  }
  if (value < bound.min || value > bound.max) {
    return `${name} must be between ${bound.min} and ${bound.max}`;
  }
  return undefined;
}

/** Parse and validate a JSON value as calculator input. */
export function validateVercelSavingsInput(body: unknown): NormalizedInput | ValidationFailure {
  if (body === null || typeof body !== "object" || Array.isArray(body)) {
    return {
      error: "Body must be a JSON object with team_seats and monthly_bandwidth_gb.",
      schema: REQUEST_SCHEMA_HINT,
    };
  }
  const raw = body as Record<string, unknown>;
  const unknown = Object.keys(raw).filter((key) => !(key in FIELDS));
  if (unknown.length > 0) {
    return {
      error: `Unknown field${unknown.length === 1 ? "" : "s"}: ${unknown.join(", ")}.`,
      schema: REQUEST_SCHEMA_HINT,
      fields: Object.fromEntries(unknown.map((key) => [key, "not in schema"])),
    };
  }

  const fields: Record<string, string> = {};
  for (const [name, bound] of Object.entries(FIELDS) as [
    keyof VercelSavingsInput,
    (typeof FIELDS)[keyof VercelSavingsInput],
  ][]) {
    const value = raw[name];
    if (value === undefined || value === null) {
      if (bound.required) fields[name] = "required";
      continue;
    }
    const problem = checkNumber(name, value, bound);
    if (problem) fields[name] = problem;
  }
  if (Object.keys(fields).length > 0) {
    return {
      error: "Request failed validation. See fields and schema for the accepted shape.",
      schema: REQUEST_SCHEMA_HINT,
      fields,
    };
  }

  return {
    team_seats: raw.team_seats as number,
    monthly_bandwidth_gb: raw.monthly_bandwidth_gb as number,
    function_gb_hours: (raw.function_gb_hours as number | undefined) ?? 0,
    function_invocations: (raw.function_invocations as number | undefined) ?? 0,
    image_optimizations: (raw.image_optimizations as number | undefined) ?? 0,
    build_minutes: (raw.build_minutes as number | undefined) ?? 0,
    ...(raw.server_count !== undefined ? { server_count: raw.server_count as number } : {}),
  };
}
