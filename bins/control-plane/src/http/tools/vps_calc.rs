//! Pure VPS sizing: framework/apps/traffic/DB → DigitalOcean droplet + Weft monthly cost.

use serde::Serialize;

use super::vps_rates::{
    BANDWIDTH_PER_SERVER_GB, DO_MANAGED_POSTGRES_USD, DROPLETS, DropletSize, FLOOR_MB, PREVIEW_MB,
    PRODUCTION_MB, WEFT_BASE, WEFT_EXTRA, WEFT_INCLUDED, weft_platform_usd,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Framework {
    Next,
    Node,
    Static,
    Dockerfile,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Database {
    None,
    ManagedPostgres,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct NormalizedInput {
    pub framework: Framework,
    pub productions: u32,
    pub previews: u32,
    pub monthly_bandwidth_gb: f64,
    pub database: Database,
}

#[derive(Debug, Serialize)]
pub(super) struct Fit {
    pub reserved_mb: u32,
    pub floor_mb: u32,
    pub need_mb: u32,
    pub rationale: String,
}

#[derive(Debug, Serialize)]
pub(super) struct DropletPick {
    pub slug: &'static str,
    pub vcpus: u32,
    pub memory_mb: u32,
    pub disk_gb: u32,
    pub unit_usd: f64,
    pub count: u32,
    pub total_usd: f64,
}

#[derive(Debug, Serialize)]
pub(super) struct WeftPick {
    pub servers: u32,
    pub platform_usd: f64,
}

#[derive(Debug, Serialize)]
pub(super) struct DatabaseLine {
    pub kind: Database,
    pub unit_usd: f64,
    pub note: String,
}

#[derive(Debug, Serialize)]
pub(super) struct StackCard {
    pub title: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct VpsResult {
    pub input: NormalizedInput,
    pub fit: Fit,
    pub droplet: DropletPick,
    pub weft: WeftPick,
    pub database: DatabaseLine,
    pub total_usd: f64,
    pub stack: StackCard,
    pub rates_note: &'static str,
}

fn round_cents(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

fn framework_label(framework: Framework) -> &'static str {
    match framework {
        Framework::Next => "Next.js",
        Framework::Node => "Node",
        Framework::Static => "Static",
        Framework::Dockerfile => "Dockerfile",
        Framework::Other => "App",
    }
}

/// Pick the smallest droplet that holds `need_mb`, then enough of them for bandwidth (500 GB each).
fn pick(need_mb: u32, bandwidth_gb: f64) -> (super::vps_rates::DropletSize, u32) {
    let size = DROPLETS.iter().find(|d| d.memory_mb >= need_mb).or(DROPLETS.last()).copied().unwrap_or(
        DropletSize { slug: "s-2vcpu-4gb", vcpus: 2, memory_mb: 4096, disk_gb: 80, unit_usd: 24.0 },
    );
    let count_for_ram = if size.memory_mb >= need_mb { 1 } else { need_mb.div_ceil(size.memory_mb).max(1) };
    let count_for_bw = ((bandwidth_gb / BANDWIDTH_PER_SERVER_GB).ceil() as u32).max(1);
    (size, count_for_ram.max(count_for_bw))
}

pub(super) fn calculate(input: NormalizedInput) -> VpsResult {
    let reserved_mb = input.productions * PRODUCTION_MB + input.previews * PREVIEW_MB;
    let need_mb = reserved_mb + FLOOR_MB;
    let (size, count) = pick(need_mb, input.monthly_bandwidth_gb);
    let droplet_total = round_cents(f64::from(count) * size.unit_usd);
    let platform_usd = round_cents(weft_platform_usd(count));
    let database_kind = input.database;
    let (db_usd, db_note) = match database_kind {
        Database::None => (0.0, "No managed database — apps use their own.".to_owned()),
        Database::ManagedPostgres => (
            DO_MANAGED_POSTGRES_USD,
            "DigitalOcean Managed Postgres (starter list price). Tag droplets weft-team-<slug> so the DB trusts them (decision 0201)."
                .to_owned(),
        ),
    };
    let total_usd = round_cents(platform_usd + droplet_total + db_usd);
    let label = framework_label(input.framework);
    let title = if input.productions == 1 {
        format!("{label} on Weft")
    } else {
        format!("{label} ×{} on Weft", input.productions)
    };
    let mut lines = vec![
        format!("{count}× {} (${}/mo)", size.slug, size.unit_usd),
        if count <= WEFT_INCLUDED {
            format!("Weft hosted (${WEFT_BASE}/mo, {WEFT_INCLUDED} servers included)")
        } else {
            format!("Weft hosted (${WEFT_BASE} + {}×${WEFT_EXTRA})", count - WEFT_INCLUDED)
        },
    ];
    if db_usd > 0.0 {
        lines.push(format!("Managed Postgres (~${db_usd}/mo)"));
    }
    lines.push(format!("${total_usd} / month"));
    let rationale = format!(
        "{}×{PRODUCTION_MB} MB production + {}×{PREVIEW_MB} MB preview + {FLOOR_MB} MB free for one more production.",
        input.productions, input.previews
    );

    VpsResult {
        input,
        fit: Fit { reserved_mb, floor_mb: FLOOR_MB, need_mb, rationale },
        droplet: DropletPick {
            slug: size.slug,
            vcpus: size.vcpus,
            memory_mb: size.memory_mb,
            disk_gb: size.disk_gb,
            unit_usd: size.unit_usd,
            count,
            total_usd: droplet_total,
        },
        weft: WeftPick { servers: count, platform_usd },
        database: DatabaseLine { kind: database_kind, unit_usd: db_usd, note: db_note },
        total_usd,
        stack: StackCard { title, lines },
        rates_note: "Weft $5/mo for 2 servers + $3/extra; DigitalOcean Basic x86 list prices; Managed Postgres starter ~$15. Memory reserves match Weft placement (512 MB production / 256 MB preview).",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_stack_picks_default_droplet() {
        let result = calculate(NormalizedInput {
            framework: Framework::Next,
            productions: 1,
            previews: 2,
            monthly_bandwidth_gb: 50.0,
            database: Database::None,
        });
        assert_eq!(result.droplet.slug, "s-2vcpu-4gb");
        assert_eq!(result.droplet.count, 1);
        assert_eq!(result.weft.platform_usd, 5.0);
        assert_eq!(result.total_usd, 29.0);
        assert_eq!(result.fit.need_mb, 512 + 512 + FLOOR_MB);
    }

    #[test]
    fn many_productions_bump_size() {
        let result = calculate(NormalizedInput {
            framework: Framework::Node,
            productions: 8,
            previews: 0,
            monthly_bandwidth_gb: 0.0,
            database: Database::ManagedPostgres,
        });
        // 8×512 + 512 floor = 4608 MB → s-4vcpu-8gb (8192)
        assert_eq!(result.droplet.slug, "s-4vcpu-8gb");
        assert_eq!(result.database.unit_usd, 15.0);
        assert_eq!(result.total_usd, 48.0 + 5.0 + 15.0);
    }

    #[test]
    fn bandwidth_adds_droplets() {
        let result = calculate(NormalizedInput {
            framework: Framework::Static,
            productions: 1,
            previews: 0,
            monthly_bandwidth_gb: 1200.0,
            database: Database::None,
        });
        assert_eq!(result.droplet.count, 3);
        assert_eq!(result.droplet.slug, "s-2vcpu-4gb");
    }
}
