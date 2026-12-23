import { Children, type ReactNode } from "react";

import { spans } from "./spans.ts";

/** `text` with each backticked span drawn as code, and each time kept on one line (see `spans`). */
export function Words({ text }: { text: string }) {
  return (
    <>
      {spans(text).map((span, index) =>
        span.code ? (
          // The spans of one string never move, so their place is their identity.
          <code key={index} className="rounded bg-muted px-1 py-px font-mono text-[0.9em] text-foreground">
            {span.text}
          </code>
        ) : span.time ? (
          <span key={index} className="whitespace-nowrap">
            {span.text}
          </span>
        ) : (
          span.text
        ),
      )}
    </>
  );
}

/** `children` with every string among them read by `Words`. */
export function withWords(children: ReactNode): ReactNode {
  return Children.map(children, (child) => (typeof child === "string" ? <Words text={child} /> : child));
}
