page.start({
  tool: "vps_size",
  nothing: "There is nothing to size.",
  draw: ({ droplet, weft, total_usd }) => [
    page.line("The server", `${page.words(droplet?.count, "1")} × ${page.words(droplet?.slug, "not known")}`),
    page.line("Its memory", `${page.words(droplet?.memory_mb, "?")} MB`),
    page.line("Its processors", page.words(droplet?.vcpus, "not known")),
    page.line("Weft, a month", page.money(weft?.platform_usd)),
    page.line("All of it, a month", page.money(total_usd)),
  ],
});
