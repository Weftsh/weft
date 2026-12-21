// Client-side search + category filter for /marketplace. All apps stay in the DOM; this only
// toggles hidden and updates the live region. Keyboard-friendly: native input/select + Enter.

const root = document.querySelector<HTMLElement>("[data-marketplace]");
if (root) {
  const search = root.querySelector<HTMLInputElement>("[data-marketplace-search]");
  const category = root.querySelector<HTMLSelectElement>("[data-marketplace-category]");
  const cards = [...root.querySelectorAll<HTMLElement>("[data-marketplace-app]")];
  const empty = root.querySelector<HTMLElement>("[data-marketplace-empty]");
  const count = root.querySelector<HTMLElement>("[data-marketplace-count]");

  const apply = () => {
    const q = (search?.value ?? "").trim().toLowerCase();
    const cat = category?.value ?? "";
    let shown = 0;
    for (const card of cards) {
      const hay = card.dataset.search ?? "";
      const matchQ = !q || hay.includes(q);
      const matchCat = !cat || card.dataset.category === cat;
      const visible = matchQ && matchCat;
      card.hidden = !visible;
      if (visible) shown += 1;
    }
    if (empty) empty.hidden = shown !== 0;
    if (count) {
      count.textContent = shown === 1 ? "1 app" : `${shown} apps`;
    }
  };

  search?.addEventListener("input", apply);
  category?.addEventListener("change", apply);
  apply();
}
