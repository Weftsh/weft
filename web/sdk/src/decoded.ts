/**
 * The text a percent-encoded one stands for, or, where it is no encoding, that text as it is: the browser's own
 * `decodeURIComponent` throws there, which takes the whole page with it.
 */
export function decoded(text: string): string {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
}
