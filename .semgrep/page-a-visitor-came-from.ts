export function firstTouch(): Record<string, string> {
  const touch: Record<string, string> = {};
  // ruleid: page-a-visitor-came-from
  const outside = document.referrer && new URL(document.referrer).host !== location.host;
  // ruleid: page-a-visitor-came-from
  if (outside) touch.ref = window.document.referrer;
  // ruleid: page-a-visitor-came-from
  const { title, referrer: page } = document;
  // ok: page-a-visitor-came-from
  touch.ref = cameFrom(document, location.host);
  // ok: page-a-visitor-came-from
  fetch(`/hit?${title}${page}`, { referrerPolicy: "no-referrer" });
  return touch;
}
