//! Per-team DigitalOcean tags on droplets Weft makes (decision 0199): one tag every droplet carries so Managed
//! Postgres, Redis/Valkey and Cloud Firewalls can trust the team's servers without listing each droplet id.

use crate::ids::TeamId;

/// The tag every server Weft makes carries, so it lists and removes only its own (decision 0021).
pub const CLOUD_TAG: &str = "weft";

/// DigitalOcean's tag alphabet: lowercase letters, digits, `:`, `-` and `_`, at most 255 characters.
pub fn sanitize_do_tag(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(255));
    for c in raw.chars() {
        if out.len() >= 255 {
            break;
        }
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_') {
            out.push(c);
        } else {
            out.push('-');
        }
    }
    out
}

/// The team's own DigitalOcean tag: `weft-team-<slug>`, derived from its id, held to DO's tag format.
pub fn team_do_tag(team: &TeamId) -> String {
    let slug = sanitize_do_tag(team.as_str());
    let mut tag = format!("weft-team-{slug}");
    if tag.len() > 255 {
        tag.truncate(255);
    }
    tag
}

/// Tags every droplet Weft makes for `team` on DigitalOcean: the platform tag and the team's own.
pub fn do_firewall_tags(team: &TeamId) -> Vec<String> {
    vec![CLOUD_TAG.to_owned(), team_do_tag(team)]
}

#[cfg(test)]
#[path = "cloud_tag_tests.rs"]
mod tests;
