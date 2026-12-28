// What asks one of Weft's keyless tools for a page, and knows which question is the newest: an answer may come after
// that of a later question, and a page draws only what answers what it says now (decision 0211).

/** What came of a question. Nothing of an answer that came too late is told, so no page can draw it. */
export type Told<Answer> =
  | { readonly is: "answer"; readonly answer: Answer }
  | { readonly is: "refused"; readonly words: string }
  | { readonly is: "late" };

async function told<Answer>(tool: string, question: unknown, unreachable: string): Promise<Told<Answer>> {
  try {
    const response = await fetch(`/api/tools/${tool}?source=web-widget`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-weft-tool-source": "web-widget",
      },
      body: JSON.stringify(question),
    });
    const payload = await response.json();
    if (response.ok) return { is: "answer", answer: payload as Answer };
    return { is: "refused", words: payload.error ?? `Request failed (${response.status})` };
  } catch (error) {
    return { is: "refused", words: error instanceof Error ? error.message : unreachable };
  }
}

/** The answers of the tool at `/api/tools/<tool>`. `unreachable` is said of a request that fails without words. */
export function answersOf<Answer>(tool: string, unreachable: string) {
  let newest = 0;
  /** What was asked is no longer what the page says: every answer still on its way comes too late. */
  const changed = (): void => {
    newest += 1;
  };
  /** Asks, which makes every question before this one an old one. It never rejects. */
  const ask = async (question: unknown): Promise<Told<Answer>> => {
    changed();
    const mine = newest;
    const came = await told<Answer>(tool, question, unreachable);
    return mine === newest ? came : { is: "late" };
  };
  return { changed, ask };
}
