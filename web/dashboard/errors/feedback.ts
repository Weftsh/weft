// In-app dashboard feedback: posted same origin to `POST /v1/feedback`, which forwards to PostHog as
// `weft_feedback_submitted` with `product: weft`, `source: weft-frontend` and `surface: dashboard`.

export const FEEDBACK_ENDPOINT = "/v1/feedback";
export const FEEDBACK_CATEGORIES = ["bug", "idea", "other"] as const;
export type FeedbackCategory = (typeof FEEDBACK_CATEGORIES)[number];

export const MESSAGE_MAX = 2000;
export const PATH_MAX = 200;

export interface FeedbackPayload {
  readonly category: FeedbackCategory;
  readonly message: string;
  readonly page: string;
}

/** Strips query string and hash from a page path and trims/caps the feedback message. */
export function buildFeedbackPayload(
  category: FeedbackCategory,
  message: string,
  pathname: string,
): FeedbackPayload | undefined {
  const trimmed = message.trim().slice(0, MESSAGE_MAX);
  if (!trimmed) return undefined;
  const cleanPath = (pathname.split(/[?#]/)[0] ?? "").trim().slice(0, PATH_MAX) || "/";
  return { category, message: trimmed, page: cleanPath };
}

export async function submitFeedback(payload: FeedbackPayload): Promise<void> {
  const response = await fetch(FEEDBACK_ENDPOINT, {
    method: "POST",
    credentials: "same-origin",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (response.ok) return;
  if (response.status === 429) {
    throw new Error("Too many feedback submissions right now. Please try again in a minute.");
  }
  throw new Error("Could not send feedback right now. Please try again.");
}
