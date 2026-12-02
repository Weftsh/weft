// The docs agents read, as Markdown (PRD: "Docs published as markdown plus llms.txt"): the agent skill and
// the reference `weft reference` generates from the contract, served as they are kept beside each other in
// `skills/weft`, so the site never holds a copy that could drift.
import type { APIRoute, GetStaticPaths } from "astro";
import agents from "../../../../../skills/weft/SKILL.md?raw";
import reference from "../../../../../skills/weft/reference.md?raw";

export const DOCS: Record<string, string> = { agents, reference };

export const getStaticPaths: GetStaticPaths = () => Object.keys(DOCS).map((doc) => ({ params: { doc } }));

export const GET: APIRoute = ({ params }) =>
  new Response(DOCS[params.doc ?? ""] ?? "", { headers: { "content-type": "text/markdown; charset=utf-8" } });
