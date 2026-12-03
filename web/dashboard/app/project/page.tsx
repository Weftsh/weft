import { Suspense } from "react";

import { ProjectPage } from "../../src/project-page.tsx";

// Which project and tab come from the query string (`/project/?name=shop&tab=deployments`), read in the browser:
// a static export cannot know project names in advance (decision 0042).
export default function Project() {
  return (
    <Suspense>
      <ProjectPage />
    </Suspense>
  );
}
