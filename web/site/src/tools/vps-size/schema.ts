// Request schema for POST /api/tools/vps-size, shared with llms.txt.

export const REQUEST_SCHEMA_HINT = {
  type: "object",
  required: ["framework", "productions"],
  properties: {
    framework: {
      enum: ["next", "node", "static", "dockerfile", "other"],
      description: "App framework label for the stack card",
    },
    productions: { type: "integer", minimum: 1, maximum: 100, description: "Production apps" },
    previews: { type: "integer", minimum: 0, maximum: 500, description: "Preview apps (0 when omitted)" },
    monthly_bandwidth_gb: {
      type: "number",
      minimum: 0,
      maximum: 10_000_000,
      description: "Egress GB per month (0 when omitted)",
    },
    database: {
      enum: ["none", "managed-postgres"],
      description: "Managed DB billed by DigitalOcean (none when omitted)",
    },
  },
} as const;

export type { ToolSource } from "../common/http.ts";
