export function Note({ text }: { text: string }) {
  // ruleid: html-from-a-string
  return <div dangerouslySetInnerHTML={{ __html: text }} />;
}

export function Plain({ text }: { text: string }) {
  // ok: html-from-a-string
  return <div>{text}</div>;
}

export function show(el: HTMLElement, text: string) {
  // ruleid: html-from-a-string
  el.innerHTML = text;
  // ok: html-from-a-string
  el.textContent = text;
  // ruleid: html-from-a-string
  eval(text);
}
