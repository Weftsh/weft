// Request schema for POST /api/tools/domain-check, shared with llms.txt.

export const REQUEST_SCHEMA_HINT = {
  type: "object",
  required: ["domain"],
  properties: {
    domain: {
      type: "string",
      minLength: 1,
      maxLength: 253,
      description: "Custom hostname, e.g. www.shop.example.com",
    },
  },
} as const;

export type { ToolSource } from "../common/http.ts";
