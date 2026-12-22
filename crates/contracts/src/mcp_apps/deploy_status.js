page.start({
  tool: "list_deployments",
  nothing: "This project has no deployments yet.",
  draw: (answered) => {
    const all = Array.isArray(answered) ? answered : [answered];
    return all.slice(0, 12).map((deployment) => {
      const title = page.words(deployment.commit_title);
      const branch = page.words(deployment.branch, "A deployment");
      const commit = page.words(deployment.commit).slice(0, 7);
      const about = [title && branch, commit, deployment.production ? "production" : "", deployment.error];
      return page.line(
        title || branch,
        page.words(deployment.status, "not made"),
        about.map((part) => page.words(part)).filter(Boolean).join(" · "),
      );
    });
  },
});
