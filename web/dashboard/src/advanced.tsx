// The knobs a form has a working default for, closed under "Advanced" (the PRD: "Advanced is never required"), saying
// what they come to when left alone, so a person ships without opening it. What is typed in them is sent with the form
// whether it is open or not. Nothing required goes here: a closed field the browser asks for could not be found. For the
// same reason it does not close over a field that is wrong, whose reason would go with it.

import { Words } from "@weft/ui";
import type { ReactNode } from "react";

interface Props {
  /** What the fields come to when left alone, in words: "as root, on port 22". */
  readonly defaults: string;
  /** Whether a field in it is wrong: it stays open until that is put right. */
  readonly wrong?: boolean;
  readonly children: ReactNode;
  readonly className?: string;
}

export function Advanced({ defaults, wrong = false, children, className = "" }: Props) {
  return (
    <details className={`text-sm ${className}`}>
      <summary
        className="w-fit cursor-pointer py-0.5 text-muted-foreground hover:text-foreground"
        onClick={(event) => wrong && event.preventDefault()}
      >
        Advanced: <Words text={defaults} />
      </summary>
      <div className="mt-2.5 grid gap-3 sm:grid-cols-2">{children}</div>
    </details>
  );
}
