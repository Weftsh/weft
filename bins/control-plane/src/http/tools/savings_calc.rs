//! Deterministic Vercel Pro vs Weft + DigitalOcean bill comparison. Pure: no I/O.

use serde::Serialize;

use super::savings_rates::{
    BANDWIDTH_PER_SERVER_GB, DO_DROPLET_SLUG, DO_DROPLET_USD, GB_HOURS_PER_SERVER,
    VERCEL_BANDWIDTH_INCLUDED_GB, VERCEL_BANDWIDTH_OVERAGE_USD_PER_GB, VERCEL_BUILD_USD_PER_MINUTE,
    VERCEL_GB_HOUR_USD, VERCEL_IMAGE_INCLUDED, VERCEL_IMAGE_USD_PER_THOUSAND,
    VERCEL_INVOCATION_USD_PER_MILLION, VERCEL_SEAT_USD, VERCEL_USAGE_CREDIT_USD, WEFT_BASE_USD,
    WEFT_EXTRA_SERVER_USD, WEFT_INCLUDED_SERVERS,
};

#[derive(Debug, Clone, Serialize)]
pub(super) struct NormalizedInput {
    pub team_seats: u32,
    pub monthly_bandwidth_gb: f64,
    pub function_gb_hours: f64,
    pub function_invocations: f64,
    pub image_optimizations: f64,
    pub build_minutes: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_count: Option<u32>,
}

#[derive(Debug, Serialize)]
pub(super) struct MoneyLine {
    pub label: String,
    pub amount_usd: f64,
}

#[derive(Debug, Serialize)]
pub(super) struct SavingsResult {
    pub input: NormalizedInput,
    pub vercel: VercelBill,
    pub weft: WeftBill,
    pub savings: Savings,
    pub rates_note: &'static str,
}

#[derive(Debug, Serialize)]
pub(super) struct VercelBill {
    pub seats_usd: f64,
    pub bandwidth_usd: f64,
    pub compute_usd: f64,
    pub images_usd: f64,
    pub builds_usd: f64,
    pub usage_credit_applied_usd: f64,
    pub total_usd: f64,
    pub lines: Vec<MoneyLine>,
}

#[derive(Debug, Serialize)]
pub(super) struct WeftBill {
    pub platform_usd: f64,
    pub servers: u32,
    pub droplet: Droplet,
    pub total_usd: f64,
    pub lines: Vec<MoneyLine>,
}

#[derive(Debug, Serialize)]
pub(super) struct Droplet {
    pub slug: &'static str,
    pub count: u32,
    pub unit_usd: f64,
    pub total_usd: f64,
    pub rationale: String,
}

#[derive(Debug, Serialize)]
pub(super) struct Savings {
    pub monthly_usd: f64,
    pub annual_usd: f64,
    pub percent: f64,
}

fn round_cents(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

fn recommend_servers(input: &NormalizedInput) -> (u32, String) {
    if let Some(count) = input.server_count {
        return (count, format!("Caller set server_count={count}."));
    }
    let by_bandwidth = ((input.monthly_bandwidth_gb / BANDWIDTH_PER_SERVER_GB).ceil() as u32).max(1);
    let by_compute = ((input.function_gb_hours / GB_HOURS_PER_SERVER).ceil() as u32).max(1);
    let count = by_bandwidth.max(by_compute).max(1);
    (
        count,
        format!(
            "Sized from max(1, ceil(bandwidth/{BANDWIDTH_PER_SERVER_GB}GB), ceil(gb-hours/{GB_HOURS_PER_SERVER})) → {count}."
        ),
    )
}

fn weft_platform_usd(servers: u32) -> f64 {
    WEFT_BASE_USD + f64::from(servers.saturating_sub(WEFT_INCLUDED_SERVERS)) * WEFT_EXTRA_SERVER_USD
}

fn vercel_bill(raw: &NormalizedInput) -> VercelBill {
    let seats_usd = f64::from(raw.team_seats) * VERCEL_SEAT_USD;
    let bandwidth_usd = (raw.monthly_bandwidth_gb - VERCEL_BANDWIDTH_INCLUDED_GB).max(0.0)
        * VERCEL_BANDWIDTH_OVERAGE_USD_PER_GB;
    let compute_raw = raw.function_gb_hours * VERCEL_GB_HOUR_USD
        + (raw.function_invocations / 1_000_000.0) * VERCEL_INVOCATION_USD_PER_MILLION;
    let images_raw = ((raw.image_optimizations - VERCEL_IMAGE_INCLUDED).max(0.0) / 1_000.0)
        * VERCEL_IMAGE_USD_PER_THOUSAND;
    let builds_raw = raw.build_minutes * VERCEL_BUILD_USD_PER_MINUTE;
    let usage_before_credit = compute_raw + images_raw + builds_raw;
    let credit = VERCEL_USAGE_CREDIT_USD.min(usage_before_credit);
    let after_credit = usage_before_credit - credit;
    let scale = if usage_before_credit > 0.0 { after_credit / usage_before_credit } else { 0.0 };
    let compute_usd = round_cents(compute_raw * scale);
    let images_usd = round_cents(images_raw * scale);
    let builds_usd = round_cents(builds_raw * scale);
    let bandwidth_rounded = round_cents(bandwidth_usd);
    let seats_rounded = round_cents(seats_usd);
    let total_usd = round_cents(seats_rounded + bandwidth_rounded + compute_usd + images_usd + builds_usd);
    let seat_label = if raw.team_seats == 1 {
        format!("1 Pro seat × ${VERCEL_SEAT_USD}")
    } else {
        format!("{} Pro seats × ${VERCEL_SEAT_USD}", raw.team_seats)
    };
    let overage_gb = (raw.monthly_bandwidth_gb - VERCEL_BANDWIDTH_INCLUDED_GB).max(0.0);
    VercelBill {
        seats_usd: seats_rounded,
        bandwidth_usd: bandwidth_rounded,
        compute_usd,
        images_usd,
        builds_usd,
        usage_credit_applied_usd: round_cents(credit),
        total_usd,
        lines: vec![
            MoneyLine { label: seat_label, amount_usd: seats_rounded },
            MoneyLine {
                label: format!("Bandwidth overage ({overage_gb} GB)"),
                amount_usd: bandwidth_rounded,
            },
            MoneyLine {
                label: "Functions (GB-hours + invocations, after credit)".into(),
                amount_usd: compute_usd,
            },
            MoneyLine { label: "Image Optimization (after credit)".into(), amount_usd: images_usd },
            MoneyLine { label: "Build minutes (after credit)".into(), amount_usd: builds_usd },
        ],
    }
}

fn weft_bill(raw: &NormalizedInput) -> WeftBill {
    let (servers, rationale) = recommend_servers(raw);
    let platform_usd = round_cents(weft_platform_usd(servers));
    let droplet_total = round_cents(f64::from(servers) * DO_DROPLET_USD);
    let total_usd = round_cents(platform_usd + droplet_total);
    let platform_label = if servers <= WEFT_INCLUDED_SERVERS {
        format!("Weft hosted ({WEFT_INCLUDED_SERVERS} servers included)")
    } else {
        format!("Weft hosted (base + {} extra × ${WEFT_EXTRA_SERVER_USD})", servers - WEFT_INCLUDED_SERVERS)
    };
    WeftBill {
        platform_usd,
        servers,
        droplet: Droplet {
            slug: DO_DROPLET_SLUG,
            count: servers,
            unit_usd: DO_DROPLET_USD,
            total_usd: droplet_total,
            rationale,
        },
        total_usd,
        lines: vec![
            MoneyLine { label: platform_label, amount_usd: platform_usd },
            MoneyLine {
                label: format!("{servers} × DigitalOcean {DO_DROPLET_SLUG} @ ${DO_DROPLET_USD}/mo"),
                amount_usd: droplet_total,
            },
        ],
    }
}

pub(super) fn calculate(raw: NormalizedInput) -> SavingsResult {
    let vercel = vercel_bill(&raw);
    let weft = weft_bill(&raw);
    let monthly = round_cents(vercel.total_usd - weft.total_usd);
    let percent =
        if vercel.total_usd > 0.0 { round_cents((monthly / vercel.total_usd) * 100.0) } else { 0.0 };
    SavingsResult {
        input: raw,
        vercel,
        weft,
        savings: Savings { monthly_usd: monthly, annual_usd: round_cents(monthly * 12.0), percent },
        rates_note: "Vercel Pro public rates (seat, Flat Rate CDN 1 TB, Fast Data Transfer overage, Fluid compute, images, $20 usage credit) vs Weft $5/mo for 2 servers + $3/extra and DigitalOcean s-2vcpu-4gb at list price.",
    }
}
