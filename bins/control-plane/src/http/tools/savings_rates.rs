//! Published rates the savings calculator uses (same numbers as weft.sh/pricing and Vercel Pro).

pub(super) const VERCEL_SEAT_USD: f64 = 20.0;
pub(super) const VERCEL_BANDWIDTH_INCLUDED_GB: f64 = 1024.0;
pub(super) const VERCEL_BANDWIDTH_OVERAGE_USD_PER_GB: f64 = 0.15;
pub(super) const VERCEL_GB_HOUR_USD: f64 = 0.0106;
pub(super) const VERCEL_INVOCATION_USD_PER_MILLION: f64 = 0.6;
pub(super) const VERCEL_IMAGE_INCLUDED: f64 = 5_000.0;
pub(super) const VERCEL_IMAGE_USD_PER_THOUSAND: f64 = 0.05;
pub(super) const VERCEL_BUILD_USD_PER_MINUTE: f64 = 0.014;
pub(super) const VERCEL_USAGE_CREDIT_USD: f64 = 20.0;

pub(super) const WEFT_BASE_USD: f64 = 5.0;
pub(super) const WEFT_EXTRA_SERVER_USD: f64 = 3.0;
pub(super) const WEFT_INCLUDED_SERVERS: u32 = 2;
pub(super) const DO_DROPLET_USD: f64 = 24.0;
pub(super) const DO_DROPLET_SLUG: &str = "s-2vcpu-4gb";
pub(super) const BANDWIDTH_PER_SERVER_GB: f64 = 500.0;
pub(super) const GB_HOURS_PER_SERVER: f64 = 100.0;
