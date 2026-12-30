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

// Beside a project's address, which is there without it.
const head = () => import("./project-head.tsx");
export const Uptime = later(() => head().then((m) => m.Uptime), true);
// Under a project's name while it is stopped, and for what a screen reader is told once it is not.
export const StoppedNotice = later(() => head().then((m) => m.StoppedNotice), true);

export const Members = later(() => import("./members.tsx").then((m) => m.Members));
export const Tokens = later(() => import("./tokens.tsx").then((m) => m.Tokens));
export const Webhooks = later(() => import("./webhooks.tsx").then((m) => m.Webhooks));
export const Activity = later(() => import("./activity.tsx").then((m) => m.Activity));
export const TeamStorage = later(() => import("./team-storage.tsx").then((m) => m.TeamStorage));

// Only somebody in the demo sees it, or on the way in.
export const DemoPart = later(() => import("./demo-parts.tsx").then((m) => m.DemoPart), true);

export const DeployForm = later(() => import("./deploy-form.tsx").then((m) => m.DeployForm));
const details = () => import("./row-details.tsx");
export const BuildOutput = later(() => details().then((m) => m.Output));
export const RunningList = later(() => details().then((m) => m.RunningList));
export const DeployRunTimeline = later(() => details().then((m) => m.DeployRunTimeline), true);
export const NewProject = later(() => import("./new-project.tsx").then((m) => m.NewProject));
const networks = () => import("./network-parts.tsx");
export const NetworkCard = later(() => networks().then((m) => m.NetworkCard));
export const NewNetwork = later(() => networks().then((m) => m.NewNetwork));
