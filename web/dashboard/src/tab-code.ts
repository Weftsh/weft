// The code of each tab of a project's page and the team's page, loaded when the tab is first drawn or sooner, when
// it is about to be (`preload.ts`).

import { later } from "./later.tsx";

export const Variables = later(() => import("./variables.tsx").then((m) => m.Variables));
export const Domains = later(() => import("./domains.tsx").then((m) => m.Domains));
export const Logs = later(() => import("./logs.tsx").then((m) => m.Logs));
export const Access = later(() => import("./access.tsx").then((m) => m.Access));
export const Settings = later(() => import("./settings.tsx").then((m) => m.Settings));

export const Members = later(() => import("./members.tsx").then((m) => m.Members));
export const Tokens = later(() => import("./tokens.tsx").then((m) => m.Tokens));
export const Activity = later(() => import("./activity.tsx").then((m) => m.Activity));
