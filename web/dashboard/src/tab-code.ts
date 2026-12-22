// The code of each tab of a project's page and the team's page, and of the forms and views below what a visit is
// for, loaded when first drawn or sooner, when about to be or once the browser is idle (`preload.ts`).

import { later } from "./later.tsx";

export const Variables = later(() => import("./variables.tsx").then((m) => m.Variables));
export const Domains = later(() => import("./domains.tsx").then((m) => m.Domains));
export const Logs = later(() => import("./logs.tsx").then((m) => m.Logs));
export const Metrics = later(() => import("./metrics.tsx").then((m) => m.Metrics));
export const Jobs = later(() => import("./jobs.tsx").then((m) => m.Jobs));
export const Access = later(() => import("./access.tsx").then((m) => m.Access));
export const Settings = later(() => import("./settings.tsx").then((m) => m.Settings));

export const Members = later(() => import("./members.tsx").then((m) => m.Members));
export const Tokens = later(() => import("./tokens.tsx").then((m) => m.Tokens));
export const Webhooks = later(() => import("./webhooks.tsx").then((m) => m.Webhooks));
export const Activity = later(() => import("./activity.tsx").then((m) => m.Activity));
export const TeamStorage = later(() => import("./team-storage.tsx").then((m) => m.TeamStorage));

export const DeployForm = later(() => import("./deploy-form.tsx").then((m) => m.DeployForm));
export const BuildOutput = later(() => import("./build-output.tsx").then((m) => m.Output));
export const RunningList = later(() => import("./running-list.tsx").then((m) => m.RunningList));
export const NewProject = later(() => import("./new-project.tsx").then((m) => m.NewProject));
export const NetworkCard = later(() => import("./network-card.tsx").then((m) => m.NetworkCard));

export const MarketplaceServiceCard = later(() =>
  import("./marketplace-service-card.tsx").then((m) => m.MarketplaceServiceCard),
);
export const MarketplaceCatalogCard = later(() =>
  import("./marketplace-catalog-card.tsx").then((m) => m.MarketplaceCatalogCard),
);
export const MarketplaceNeonArchitecture = later(() =>
  import("./marketplace-neon-architecture.tsx").then((m) => m.NeonArchitecture),
);
export const MarketplaceNeonTimeline = later(() =>
  import("./marketplace-neon-timeline.tsx").then((m) => m.NeonTimeline),
);
