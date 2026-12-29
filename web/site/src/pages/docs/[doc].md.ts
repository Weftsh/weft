// The docs agents read, as Markdown (PRD: "Docs published as markdown plus llms.txt"): the agent skill and
// the reference `weft reference` generates from the contract, served as they are kept beside each other in
// `skills/weft`, and the guides for people as they are kept in `docs/`, their links sent where they lead here
// (src/docs-links.mjs), so the site never holds a copy that could drift.
import type { APIRoute, GetStaticPaths } from "astro";
import agents from "../../../../../skills/weft/SKILL.md?raw";
import reference from "../../../../../skills/weft/reference.md?raw";
import quickStart from "../../../../../docs/quick-start.md?raw";
import guide from "../../../../../docs/guide.md?raw";
import selfHosting from "../../../../../docs/self-hosting.md?raw";
import { docLinks } from "../../docs-links.mjs";

export const DOCS: Record<string, string> = {
  agents,
  reference,
  "quick-start": docLinks(quickStart),
  guide: docLinks(guide),
  "self-hosting": docLinks(selfHosting),
};

export const getStaticPaths: GetStaticPaths = () => Object.keys(DOCS).map((doc) => ({ params: { doc } }));

export const GET: APIRoute = ({ params }) =>
  new Response(DOCS[params.doc ?? ""] ?? "", { headers: { "content-type": "text/markdown; charset=utf-8" } });
