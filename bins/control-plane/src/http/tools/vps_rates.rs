//! Published DigitalOcean Basic sizes and Weft platform rates for the VPS sizing tool.

use super::savings_rates::{WEFT_BASE_USD, WEFT_EXTRA_SERVER_USD, WEFT_INCLUDED_SERVERS};

pub(super) use super::savings_rates::{BANDWIDTH_PER_SERVER_GB, WEFT_BASE_USD as WEFT_BASE};
pub(super) use super::savings_rates::{
    WEFT_EXTRA_SERVER_USD as WEFT_EXTRA, WEFT_INCLUDED_SERVERS as WEFT_INCLUDED,
};

/// Memory Weft reserves for one production app on a server (guide / placement).
pub(super) const PRODUCTION_MB: u32 = 512;
/// Memory Weft reserves for one preview.
pub(super) const PREVIEW_MB: u32 = 256;
/// Keep this much free so one more production still fits.
pub(super) const FLOOR_MB: u32 = 512;

/// Starter DigitalOcean Managed Postgres list price (tool estimate only).
pub(super) const DO_MANAGED_POSTGRES_USD: f64 = 15.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct DropletSize {
    pub slug: &'static str,
    pub vcpus: u32,
    pub memory_mb: u32,
    pub disk_gb: u32,
    pub unit_usd: f64,
}

/// Public Basic x86 sizes Weft can run on, smallest first. `s-1vcpu-1gb` is skipped: too small for
/// agent + router + one production.
pub(super) const DROPLETS: &[DropletSize] = &[
    DropletSize { slug: "s-2vcpu-4gb", vcpus: 2, memory_mb: 4096, disk_gb: 80, unit_usd: 24.0 },
    DropletSize { slug: "s-4vcpu-8gb", vcpus: 4, memory_mb: 8192, disk_gb: 160, unit_usd: 48.0 },
    DropletSize { slug: "s-8vcpu-16gb", vcpus: 8, memory_mb: 16384, disk_gb: 320, unit_usd: 96.0 },
];

pub(super) fn weft_platform_usd(servers: u32) -> f64 {
    WEFT_BASE_USD + f64::from(servers.saturating_sub(WEFT_INCLUDED_SERVERS)) * WEFT_EXTRA_SERVER_USD
}
