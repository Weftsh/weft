// Request schema for POST /api/tools/nextjs-dockerfile, shared with llms.txt.

export const REQUEST_SCHEMA_HINT = {
  type: "object",
  properties: {
    package_manager: { enum: ["npm", "pnpm", "yarn"], default: "npm" },
    node_major: { enum: [20, 22], default: 22 },
    output: { enum: ["standalone"], default: "standalone" },
  },
} as const;

export type { ToolSource } from "../common/http.ts";
