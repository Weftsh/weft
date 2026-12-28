async function refresh(el: HTMLElement): Promise<void> {
  const body = readParams(formOf(el));
  // ruleid: tool-asked-outside-its-module
  const response = await fetch("/api/tools/vercel-savings?source=web-widget", {
    method: "POST",
    headers: {
      "content-type": "application/json",
      "x-weft-tool-source": "web-widget",
    },
    body: JSON.stringify(body),
  });
  draw(el, await response.json());
}

async function refreshByItsLongName(el: HTMLElement): Promise<void> {
  // ruleid: tool-asked-outside-its-module
  const response = await window.fetch("/api/tools/vercel-savings?source=web-widget");
  draw(el, await response.json());
}

const bills = answersOf<SavingsAnswer>("vercel-savings", "Could not reach the calculator API.");

async function refreshed(el: HTMLElement): Promise<void> {
  // ok: tool-asked-outside-its-module
  const told = await bills.ask(readParams(formOf(el)));
  if (told.is === "answer") draw(el, told.answer);
}
