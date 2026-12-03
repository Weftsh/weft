import { Suspense } from "react";

import { TeamPage } from "../../src/team-page.tsx";

// Which tab comes from the query string (`/team/?tab=tokens`), read in the browser (decision 0042).
export default function Team() {
  return (
    <Suspense>
      <TeamPage />
    </Suspense>
  );
}
