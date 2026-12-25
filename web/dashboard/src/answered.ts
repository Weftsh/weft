// Which reads this page has had an answer of its own to, and not only one kept from before (decision 0263). Each part
// that reads says so here (`useOperation`), so a form is told by the name of the read it starts from (`current.tsx`),
// wherever on the page that is made.

interface Part {
  readonly id: string;
  readonly current: boolean;
}

const parts = new Set<Part>();
const told = new Set<() => void>();
const tell = () => told.forEach((each) => each());

/** A part that reads `id`, and whether it has its own answer yet; what it returns takes the part away. */
export function reads(id: string, current: boolean): () => void {
  const part = { id, current };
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

/** Calls `each` whenever a part comes, is answered or goes, until what it returns is called. */
export function whenAnswered(each: () => void): () => void {
  told.add(each);
  return () => void told.delete(each);
}
