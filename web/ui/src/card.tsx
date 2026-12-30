import type { ReactNode } from "react";

import { cx, dressed } from "./cx.ts";
import { withWords } from "./words.tsx";

/** A panel on the page: a bordered card with an optional heading and actions on the right. */
export function Card({
  title,
  actions,
  children,
  className,
}: {
  title?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      className={dressed(
        "own:min-w-0 own:rounded-lg own:border own:border-border own:bg-card own:p-4 own:sm:p-6",
        className,
      )}
    >
      {title || actions ? (
        <header className="mb-4 flex flex-wrap items-center justify-between gap-2">
          {title ? <h2 className="text-base font-semibold text-foreground">{title}</h2> : <span />}
          {actions}
        </header>
      ) : null}
      {children}
    </section>
  );
}

/**
 * Something the person should read: an error from the API, or a note. Errors are announced as they appear; text
 * between backticks, as the API writes commands and names, is drawn as code. What it says of several things has a line
 * for each, such as each step left to do by hand: a line break in its text is drawn as one.
 */
export function Notice({ tone = "note", children }: { tone?: "note" | "error"; children: ReactNode }) {
  const error = tone === "error";
  return (
    <div
      role={error ? "alert" : "status"}
      className={cx(
        "whitespace-pre-line rounded-md border px-3 py-2 text-sm",
        error ? "border-danger/40 bg-danger/10 text-danger" : "border-border bg-muted text-foreground",
      )}
    >
      {withWords(children)}
    </div>
  );
}
