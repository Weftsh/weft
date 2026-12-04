// `/schema/platform.json`: the schema a platform.json names in `$schema` (decision 0061), served as it is kept
// beside the agent skill in `skills/weft`. Every deploy is checked against this same file, so what an editor
// completes from and what a deploy is held to cannot drift.
import type { APIRoute } from "astro";
import schema from "../../../../../skills/weft/platform.schema.json?raw";

export const GET: APIRoute = () =>
  new Response(schema, { headers: { "content-type": "application/schema+json; charset=utf-8" } });
