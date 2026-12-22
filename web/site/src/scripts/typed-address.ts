// What a visitor typed, in the page's address: in its fragment alone, which no request carries and analytics leaves out
// (decision 0211), so that a link to a tool still opens what it names.

export function typedInAddress(name: string): string | null {
  return new URLSearchParams(location.hash.slice(1)).get(name);
}

export function keepInAddress(name: string, typed: string): void {
  const fragment = typed && `#${new URLSearchParams({ [name]: typed })}`;
  history.replaceState(null, "", `${location.pathname}${location.search}${fragment}`);
}
