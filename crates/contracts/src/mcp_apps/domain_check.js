page.start({
  tool: "domain_check",
  nothing: "There is nothing to say of it.",
  draw: ({ domain, zone, recommended }) => {
    const dns = recommended?.dns ?? {};
    const [name, value] = [page.words(dns.name), page.words(dns.value)];
    const caa = Array.isArray(recommended?.caa) ? recommended.caa : [];
    return [
      page.line("Domain", page.words(domain), page.words(zone) ? `in the zone ${page.words(zone)}` : ""),
      page.line(`${page.words(dns.type, "Record")} record`, value, value.includes("<project>") ? `${name}, <project> being your project's name` : name),
      ...caa.map((record) => page.line(`CAA ${page.words(record?.tag)}`, page.words(record?.value), "only where the zone has CAA records already")),
    ];
  },
});
