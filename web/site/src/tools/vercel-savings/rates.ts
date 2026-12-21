// Published rates the savings calculator uses. Vercel Pro figures match vercel.com/pricing (seat fee,
// Flat Rate CDN 1 TB, on-demand Fast Data Transfer, Fluid compute, image transforms, and the $20
// monthly usage credit). Weft's hosted fee and DigitalOcean's s-2vcpu-4gb match weft.sh/pricing and
// the size Weft makes on DigitalOcean (decision 0171). Change a number here, nowhere else.

/** Vercel Pro: dollars per deploying seat each month. */
export const VERCEL_SEAT_USD = 20;
/** Vercel Pro Flat Rate CDN: included Fast Data Transfer in GB. */
export const VERCEL_BANDWIDTH_INCLUDED_GB = 1024;
/** Vercel on-demand Fast Data Transfer, dollars per GB after the included allotment. */
export const VERCEL_BANDWIDTH_OVERAGE_USD_PER_GB = 0.15;
/** Vercel Fluid provisioned memory, dollars per GB-hour. */
export const VERCEL_GB_HOUR_USD = 0.0106;
/** Vercel Function invocations, dollars per million. */
export const VERCEL_INVOCATION_USD_PER_MILLION = 0.6;
/** Vercel Image Optimization transforms included each month. */
export const VERCEL_IMAGE_INCLUDED = 5_000;
/** Vercel Image Optimization, dollars per 1,000 transforms after the included allotment. */
export const VERCEL_IMAGE_USD_PER_THOUSAND = 0.05;
/** Vercel build execution overage, dollars per minute (legacy Pro on-demand rate used for estimates). */
export const VERCEL_BUILD_USD_PER_MINUTE = 0.014;
/** Vercel Pro monthly usage credit applied to compute, images and builds before overage. */
export const VERCEL_USAGE_CREDIT_USD = 20;

/** Weft hosted: dollars a month including two servers. */
export const WEFT_BASE_USD = 5;
/** Weft hosted: dollars a month for each server after the first two. */
export const WEFT_EXTRA_SERVER_USD = 3;
/** Servers included in Weft's base fee. */
export const WEFT_INCLUDED_SERVERS = 2;
/** DigitalOcean droplet Weft makes by default: s-2vcpu-4gb, dollars a month. */
export const DO_DROPLET_USD = 24;
/** Droplet slug Weft recommends when estimating DigitalOcean cost. */
export const DO_DROPLET_SLUG = "s-2vcpu-4gb";
/** Bandwidth (GB) one recommended droplet is assumed to absorb before another is suggested. */
export const BANDWIDTH_PER_SERVER_GB = 500;
/** Function GB-hours one recommended droplet is assumed to absorb before another is suggested. */
export const GB_HOURS_PER_SERVER = 100;
