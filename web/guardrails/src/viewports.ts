/** Phone and desktop widths every surface must fit without sideways scroll (WEF-84). */
export const GUARDRAIL_VIEWPORTS = [375, 390, 414, 768, 1280] as const;

export type GuardrailWidth = (typeof GUARDRAIL_VIEWPORTS)[number];
