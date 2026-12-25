// Which reads this page has had an answer of its own to, and not only one kept from before (decision 0263). Each part
// that reads says so here (`useOperation`), so a form is told by the name of the read it starts from (`current.tsx`),
// wherever on the page that is made, and the page can say how old what it draws is (`as-it-was.ts`).

interface Part {
  readonly id: string;
  readonly current: boolean;
  /** When the answer it was opened on came, while nothing has answered or refused it since. */
  readonly keptAt: number | undefined;
  /** Since when it is so. */
  readonly begun: number;
}

const parts = new Set<Part>();
const told = new Set<() => void>();
const tell = () => told.forEach((each) => each());

/** A part that reads `id`, whether it has its own answer yet, and when the one from before came that it waits on; what
 * it returns takes the part away. */
export function reads(id: string, current: boolean, keptAt?: number): () => void {
  const part = { id, current, keptAt, begun: Date.now() };
  parts.add(part);
  tell();
  return () => {
    parts.delete(part);
    tell();
  };
}

/** Whether every part that reads `id` has its own answer: never for a read that nobody makes. */
export function answered(id: string): boolean {
  const those = [...parts].filter((part) => part.id === id);
  return those.length > 0 && those.every((part) => part.current);
}

/** The parts that draw an answer from before while their first own one is on its way. */
export function onOldAnswers(): readonly { readonly keptAt: number; readonly begun: number }[] {
  return [...parts].flatMap(({ keptAt, begun }) => (keptAt === undefined ? [] : [{ keptAt, begun }]));
}

/** Calls `each` whenever a part comes, is answered or goes, until what it returns is called. */
export function whenAnswered(each: () => void): () => void {
  told.add(each);
  return () => void told.delete(each);
}
