// Public surface of the vercel.json compatibility checker widget (API lives on weft-control-plane).

export { PRESETS, presetById } from "./presets.ts";
export {
  REQUEST_SCHEMA_HINT,
  type CompatibilityGrade,
  type CompatibilityReport,
  type FeatureNote,
  type ToolSource,
  type VercelJsonCheckResult,
} from "./schema.ts";
