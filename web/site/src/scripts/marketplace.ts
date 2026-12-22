// Search over /marketplace. Every app stays in the page: this only hides those that do not match, and a need with none
// left, and says how many are shown.

const root = document.querySelector<HTMLElement>("[data-marketplace]");
if (root) {
  const search = root.querySelector<HTMLInputElement>("[data-marketplace-search]");
  const needs = [...root.querySelectorAll<HTMLElement>("[data-marketplace-need]")];
  const empty = root.querySelector<HTMLElement>("[data-marketplace-empty]");
  const count = root.querySelector<HTMLElement>("[data-marketplace-count]");

  const apply = () => {
    const wanted = (search?.value ?? "").trim().toLowerCase();
    let shown = 0;
    for (const need of needs) {
      const apps = [...need.querySelectorAll<HTMLElement>("[data-marketplace-app]")];
      for (const app of apps) app.hidden = !(app.dataset.search ?? "").includes(wanted);
      const left = apps.filter((app) => !app.hidden).length;
      need.hidden = left === 0;
      shown += left;
    }
    if (empty) empty.hidden = shown !== 0;
    if (count) count.textContent = shown === 1 ? "1 app" : `${shown} apps`;
  };

  search?.addEventListener("input", apply);
  apply();
}
