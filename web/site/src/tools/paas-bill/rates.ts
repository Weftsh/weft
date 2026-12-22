// Approximate public list rates for the PaaS bill calculator. Figures are simplified monthly
// always-on estimates so people can compare Railway, Render and Heroku to Weft + a VPS. Change
// a number here, nowhere else. Weft hosted and DigitalOcean match weft.sh/pricing.

export type ServiceSize = "starter" | "standard" | "pro";
export type DataSize = "none" | "starter" | "standard" | "pro";

/** Dollars per month for one always-on web or worker service by size. */
export const RAILWAY_SERVICE: Record<ServiceSize, number> = {
  starter: 5,
  standard: 20,
  pro: 50,
};
export const RAILWAY_POSTGRES: Record<Exclude<DataSize, "none">, number> = {
  starter: 5,
  standard: 15,
  pro: 50,
};
export const RAILWAY_REDIS: Record<Exclude<DataSize, "none">, number> = {
  starter: 3,
  standard: 10,
  pro: 30,
};
/** Railway egress overage after the included allotment, dollars per GB. */
export const RAILWAY_BANDWIDTH_INCLUDED_GB = 100;
export const RAILWAY_BANDWIDTH_USD_PER_GB = 0.05;
/** Railway Pro seat fee (team), dollars per seat per month. */
export const RAILWAY_SEAT_USD = 20;

export const RENDER_SERVICE: Record<ServiceSize, number> = {
  starter: 7,
  standard: 25,
  pro: 85,
};
export const RENDER_POSTGRES: Record<Exclude<DataSize, "none">, number> = {
  starter: 7,
  standard: 20,
  pro: 65,
};
export const RENDER_REDIS: Record<Exclude<DataSize, "none">, number> = {
  starter: 10,
  standard: 32,
  pro: 70,
};
export const RENDER_BANDWIDTH_INCLUDED_GB = 100;
export const RENDER_BANDWIDTH_USD_PER_GB = 0.1;
export const RENDER_SEAT_USD = 19;

export const HEROKU_SERVICE: Record<ServiceSize, number> = {
  starter: 7,
  standard: 25,
  pro: 50,
};
export const HEROKU_POSTGRES: Record<Exclude<DataSize, "none">, number> = {
  starter: 5,
  standard: 9,
  pro: 50,
};
export const HEROKU_REDIS: Record<Exclude<DataSize, "none">, number> = {
  starter: 3,
  standard: 15,
  pro: 45,
};
/** Heroku includes transfer on dynos for this estimate. */
export const HEROKU_BANDWIDTH_INCLUDED_GB = 10_000;
export const HEROKU_BANDWIDTH_USD_PER_GB = 0;
export const HEROKU_SEAT_USD = 10;

/** Bandwidth (GB) one recommended droplet is assumed to absorb before another is suggested. */
export const BANDWIDTH_PER_SERVER_GB = 500;
/** Web + worker processes one droplet is assumed to hold before another is suggested. */
export const PROCESSES_PER_SERVER = 4;
