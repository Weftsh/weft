page.start({
  tool: "list_servers",
  nothing: "Your team has no servers yet.",
  draw: (answered) =>
    (Array.isArray(answered) ? answered : [answered]).slice(0, 24).map((server) => {
      const apps = Array.isArray(server.apps) ? server.apps.map((app) => page.words(app)).filter(Boolean) : [];
      const memory = typeof server.memory_mb === "number" ? `${server.memory_mb} MB of memory` : "";
      const about = [server.address ?? server.host, memory, apps.length > 0 ? `runs ${apps.join(", ")}` : "runs nothing"];
      const note = about.map((part) => page.words(part)).filter(Boolean).join(" · ");
      return page.line(page.words(server.id, "A server"), page.words(server.status, "not known"), note);
    }),
});
