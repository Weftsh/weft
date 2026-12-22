//! Skills over MCP (`io.modelcontextprotocol/skills`): deploy and migration playbooks served as
//! `skill://` resources with YAML frontmatter, discovered via `skills/list` / `skills/get`.
//! Digests are pinned (contracts may not import vendor crypto crates); a test holds them to `sha256sum`.

use serde_json::{Value, json};

/// One embedded skill (SKILL.md body including frontmatter).
#[derive(Debug, Clone, Copy)]
pub struct Skill {
    pub name: &'static str,
    pub description: &'static str,
    /// SHA-256 of `body` as 64 lowercase hex digits (no `sha256:` prefix).
    pub sha256: &'static str,
    pub body: &'static str,
}

/// Every skill this server publishes.
pub const SKILLS: &[Skill] = &[
    Skill {
        name: "deploy-to-weft",
        description: "Deploy a GitHub repository to Weft end to end — create the project if needed, deploy a branch, wait for the build, read logs on failure, and test the preview with a bypass token.",
        sha256: "2957d29f9aafe7cc312ae36a4cccca0a242eda02aa2e79273f9ebc6d050cc8d1",
        body: include_str!("mcp_skills_content/deploy-to-weft.md"),
    },
    Skill {
        name: "migrate-from-vercel",
        description: "Move a Vercel project to Weft — import repository settings and env where available, check vercel.json compatibility, cut DNS over with zero downtime, and verify TLS after the name flips.",
        sha256: "939490e2592311c0dfc6a91ec99818f550626f297d6822c204c2fe03e1f86e1e",
        body: include_str!("mcp_skills_content/migrate-from-vercel.md"),
    },
    Skill {
        name: "migrate-from-railway",
        description: "Move an app from Railway to Weft — map services to a Procfile or Dockerfile, bring env vars over safely, connect a server or cloud account, and cut traffic after a green preview.",
        sha256: "b8086aa89d4bffb02e6cb3da40c3b169289c054a6debd8401300f68e43cf9a4d",
        body: include_str!("mcp_skills_content/migrate-from-railway.md"),
    },
    Skill {
        name: "migrate-from-coolify",
        description: "Cut over from Coolify to Weft with zero-downtime DNS — deploy on Weft first, flip DNS when ready, and let Weft wait for the name before ACME so failed validations do not burn Let's Encrypt quota.",
        sha256: "cc31a6a89426f6d6d4d79a0ec425fd0297030d7b2d9932165e79399a8db030f6",
        body: include_str!("mcp_skills_content/migrate-from-coolify.md"),
    },
    Skill {
        name: "weft-starter",
        description: "Wire the Weft Nx monorepo starter (Weftsh/weft-starter) — three apps, marketplace env vars, GitHub Actions → Weft deploy, and MCP pre-wired to mcp.weft.sh.",
        sha256: "c47b9e5fd208943bead0be1564a9ffef95bc0ede4af59de6d00514832078a257",
        body: include_str!("mcp_skills_content/weft-starter.md"),
    },
];

impl Skill {
    /// Resource URI of this skill's SKILL.md.
    #[must_use]
    pub fn uri(self) -> String {
        format!("skill://{}/SKILL.md", self.name)
    }

    /// SHA-256 digest as `sha256:<hex>`.
    #[must_use]
    pub fn digest(self) -> String {
        format!("sha256:{}", self.sha256)
    }

    /// One `skills/list` / `skills/get` entry.
    #[must_use]
    pub fn as_entry(self) -> Value {
        let uri = self.uri();
        json!({
            "uri": uri,
            "frontmatter": {
                "name": self.name,
                "description": self.description
            },
            "resources": [{
                "uri": uri,
                "digest": self.digest(),
                "size": self.body.len()
            }]
        })
    }
}

/// Finds a skill by `skill://name/SKILL.md` URI or by bare name.
#[must_use]
pub fn find(uri_or_name: &str) -> Option<&'static Skill> {
    let name = uri_or_name
        .strip_prefix("skill://")
        .and_then(|rest| rest.strip_suffix("/SKILL.md"))
        .unwrap_or(uri_or_name);
    SKILLS.iter().find(|s| s.name == name)
}

/// `skills/list` result.
#[must_use]
pub fn list_result() -> Value {
    json!({
        "resultType": "complete",
        "skills": SKILLS.iter().map(|s| s.as_entry()).collect::<Vec<_>>(),
        "ttlMs": 300_000,
        "cacheScope": "public"
    })
}

/// `skills/get` result for one skill, or `None` if unknown.
#[must_use]
pub fn get_result(uri: &str) -> Option<Value> {
    let skill = find(uri)?;
    Some(json!({
        "resultType": "complete",
        "skill": skill.as_entry(),
        "ttlMs": 300_000,
        "cacheScope": "public"
    }))
}

/// `resources/read` contents for a skill file.
#[must_use]
pub fn read_contents(skill: &Skill) -> Value {
    json!({
        "resultType": "complete",
        "contents": [{
            "uri": skill.uri(),
            "mimeType": "text/markdown",
            "text": skill.body
        }],
        "ttlMs": 300_000,
        "cacheScope": "public"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};

    #[test]
    fn every_skill_has_matching_frontmatter_name() {
        for skill in SKILLS {
            assert!(skill.body.starts_with("---\n"), "{}", skill.name);
            assert!(skill.body.contains(&format!("name: {}", skill.name)), "{}", skill.name);
            assert_eq!(skill.sha256.len(), 64, "{}", skill.name);
            assert_eq!(find(&skill.uri()).map(|s| s.name), Some(skill.name));
        }
    }

    #[test]
    fn pinned_digests_match_sha256sum_of_bodies() {
        for skill in SKILLS {
            let mut child = Command::new("sha256sum")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("sha256sum");
            child.stdin.take().unwrap().write_all(skill.body.as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{}", skill.name);
            let line = String::from_utf8_lossy(&out.stdout);
            let hex = line.split_whitespace().next().unwrap_or_default();
            assert_eq!(hex, skill.sha256, "digest stale for {}: run sha256sum on the skill body", skill.name);
        }
    }

    #[test]
    fn list_includes_all_skills() {
        let listed = list_result();
        assert_eq!(listed["skills"].as_array().unwrap().len(), SKILLS.len());
        assert_eq!(listed["resultType"], "complete");
    }

    #[test]
    fn wording_is_source_available_not_open_source() {
        for skill in SKILLS {
            assert!(!skill.body.to_lowercase().contains("open-source"), "{}", skill.name);
            assert!(!skill.body.to_lowercase().contains("open source"), "{}", skill.name);
        }
    }
}
