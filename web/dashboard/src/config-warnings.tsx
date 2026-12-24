"use client";

// What a deployment's configuration asked for that Weft read but does not do (decision 0006), folded under a count on
// its row. Its code loads only for a row that has one, which most never do, and nothing stands in for it meanwhile.

export function ConfigWarnings({ warnings }: { warnings: readonly string[] }) {
  return (
    <details className="text-sm">
      <summary className="cursor-pointer py-0.5 text-busy">
        {warnings.length} configuration {warnings.length === 1 ? "warning" : "warnings"}
      </summary>
      <ul className="mt-1 list-disc pl-5 text-muted-foreground">
        {warnings.map((warning) => (
          <li key={warning}>{warning}</li>
        ))}
      </ul>
    </details>
  );
}
