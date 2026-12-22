page.start({
  tool: "vercel_savings",
  nothing: "There is nothing to compare.",
  draw: ({ vercel, weft, savings }) => {
    const server = weft?.droplet;
    return [
      page.line("Vercel Pro, a month", page.money(vercel?.total_usd)),
      page.line(
        "Weft and its server, a month",
        page.money(weft?.total_usd),
        server?.slug ? `${page.words(server.count, "1")} × ${page.words(server.slug)}` : "",
      ),
      page.line("What you save, a month", page.money(savings?.monthly_usd)),
      page.line("What you save, a year", page.money(savings?.annual_usd)),
    ];
  },
});
