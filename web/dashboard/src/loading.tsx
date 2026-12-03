// What a part of a page shows while its code or data loads. `aria-busy` is what the features wait on.

export function Loading() {
  return (
    <p aria-busy="true" className="text-sm text-muted-foreground">
      Loading…
    </p>
  );
}
