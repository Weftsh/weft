// Vercel Edge entry for POST https://weft.sh/api/tools/vercel-savings (same handler the local test server mounts).

import { handleVercelSavings } from "../../src/tools/vercel-savings/handler.ts";

export const config = { runtime: "edge" };

export default function vercelSavings(request: Request): Promise<Response> {
  return handleVercelSavings(request);
}
