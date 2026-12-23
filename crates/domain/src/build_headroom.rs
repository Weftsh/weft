//! How much of a server a Dockerfile build may take (decision 0194): enough for `cmake -j` and friends inside
//! buildah, with a floor of CPU and memory left for the agent that must keep calling the control plane and for
//! the apps already serving.

/// Percent of one core for buildah's `CPUQuota` (systemd's unit: `100%` is one core). On one processor, 70%; on
/// more, three quarters of the total, so at least a quarter of the machine (and on four or more processors, at
/// least one whole core) stays free for the agent and live apps.
#[must_use]
pub const fn cpu_quota_percent(cpus: u32) -> u32 {
    match cpus {
        0 | 1 => 70,
        n => n.saturating_mul(75),
    }
}

/// Soft memory ceiling for a buildah build (`MemoryHigh`), in bytes: three quarters of the server's RAM, with at
/// least 512 MiB reserved for the agent, the kernel and live containers when the server has that much. On a
/// machine smaller than 1 GiB the build still gets half, so the ceiling is never zero.
#[must_use]
pub const fn memory_high_bytes(total_ram_bytes: u64) -> u64 {
    const MIB: u64 = 1024 * 1024;
    const RESERVE_FLOOR: u64 = 512 * MIB;
    if total_ram_bytes == 0 {
        return 0;
    }
    let quarter = total_ram_bytes / 4;
    let reserve = if quarter > RESERVE_FLOOR { quarter } else { RESERVE_FLOOR };
    if reserve >= total_ram_bytes {
        return total_ram_bytes / 2;
    }
    total_ram_bytes - reserve
}

/// The most memory a buildah build may ever hold (`memory.max`), in bytes: half of what [`memory_high_bytes`] keeps
/// back. Past the soft ceiling a build is slowed and its memory reclaimed, which one that takes memory faster than
/// that outruns; at this one the build is what is stopped, never an app or the agent.
#[must_use]
pub const fn memory_max_bytes(total_ram_bytes: u64) -> u64 {
    let high = memory_high_bytes(total_ram_bytes);
    high + (total_ram_bytes - high) / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;

    #[test]
    fn cpu_quota_leaves_headroom_on_one_through_sixteen_processors() {
        assert_eq!(cpu_quota_percent(1), 70, "one core: 30% left for the agent");
        assert_eq!(cpu_quota_percent(2), 150, "two cores: half a core left");
        assert_eq!(cpu_quota_percent(4), 300, "four cores: one core left");
        assert_eq!(cpu_quota_percent(8), 600, "eight cores: two left");
        assert_eq!(cpu_quota_percent(16), 1200, "sixteen cores: four left");
        assert_eq!(cpu_quota_percent(0), 70, "unknown: treated as one");
        for cpus in [1_u32, 2, 4, 8, 16] {
            let quota = cpu_quota_percent(cpus);
            let headroom = cpus.saturating_mul(100).saturating_sub(quota);
            assert!(headroom >= 25, "{cpus} vCPU: headroom {headroom}% is under a quarter");
            if cpus >= 4 {
                assert!(headroom >= 100, "{cpus} vCPU: headroom {headroom}% is under one core");
            }
        }
    }

    #[test]
    fn memory_high_leaves_headroom_across_ram_sizes() {
        assert_eq!(memory_high_bytes(8 * GIB), 6 * GIB, "8 GiB: 2 GiB reserved");
        assert_eq!(memory_high_bytes(4 * GIB), 3 * GIB, "4 GiB: 1 GiB reserved");
        assert_eq!(memory_high_bytes(2 * GIB), 2 * GIB - 512 * MIB, "2 GiB: 512 MiB reserved");
        assert_eq!(memory_high_bytes(GIB), 512 * MIB, "1 GiB: half for the build");
        assert_eq!(memory_high_bytes(512 * MIB), 256 * MIB, "512 MiB: half for the build");
        assert_eq!(memory_high_bytes(0), 0);
        for &total in &[GIB, 2 * GIB, 4 * GIB, 8 * GIB, 16 * GIB] {
            let high = memory_high_bytes(total);
            let reserved = total - high;
            assert!(high > 0, "{total}: MemoryHigh must not be zero");
            assert!(reserved >= total / 4 || reserved >= 512 * MIB, "{total}: reserved {reserved}");
            assert!(high < total, "{total}: build must not take every byte");
        }
    }

    #[test]
    fn memory_max_is_past_the_soft_ceiling_and_leaves_the_server_some() {
        assert_eq!(memory_max_bytes(8 * GIB), 7 * GIB);
        assert_eq!(memory_max_bytes(0), 0);
        for &total in &[512 * MIB, GIB, 2 * GIB, 4 * GIB, 16 * GIB] {
            let max = memory_max_bytes(total);
            assert!(max > memory_high_bytes(total) && total - max >= 128 * MIB, "{total}: {max}");
        }
    }
}
