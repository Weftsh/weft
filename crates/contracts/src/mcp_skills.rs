//! Skills over MCP (`io.modelcontextprotocol/skills`): how to deploy a repository, and how to move an app here from
//! somewhere else, for an agent to read before it starts. Each is one file, whose sum a client checks it by. The sums are
//! pinned here, as this crate makes none, and a test holds them to the files (decision 0238).

use serde_json::{Value, json};

/// One skill: the whole of its `SKILL.md`, whose first lines name and describe it.
#[derive(Debug, Clone, Copy)]
pub struct Skill {
    pub name: &'static str,
    /// The SHA-256 of `body`, in hex.
    pub sha256: &'static str,
    pub body: &'static str,
}

macro_rules! skill {
    ($name:literal, $sum:literal) => {
        Skill { name: $name, sha256: $sum, body: include_str!(concat!("mcp_skills_content/", $name, ".md")) }
    };
}

pub const SKILLS: &[Skill] = &[
    skill!("deploy-to-weft", "65bb808703552edd933d5e4dca73a3cc4acad2f6eb5f84642f770e8bf8aa9886"),
    skill!("migrate-from-vercel", "c959c1c7a72f9c6811bd7806c75b4839ffcd3ee3fccf51248fc73e81f24a2f47"),
    skill!("migrate-from-railway", "b3a64047a209ee25f76ceb23b2d6d91da9291e19df45b9d24525d3d29863b914"),
    skill!("migrate-from-coolify", "59b738dfaacc9551baead08105cab61f5cf1d05c345ad7c46dabd67167455770"),
    skill!("weft-starter", "d9e424f773182d5d3574ef65214a9786872995a01ee0725fb73af4122cd0adca"),
];

impl Skill {
    pub fn uri(&self) -> String {
        format!("skill://{}/SKILL.md", self.name)
    }

    /// What it is for and when to read it, as its first lines say.
    pub fn description(&self) -> &'static str {
        let said = self.body.lines().find_map(|line| line.strip_prefix("description: "));
        said.unwrap_or_default()
    }
}

/// The skill at exactly `uri`.
pub(crate) fn at(uri: &str) -> Option<&'static Skill> {
    SKILLS.iter().find(|skill| skill.uri() == uri)
}

pub(crate) fn as_entry(skill: &Skill) -> Value {
    json!({
        "uri": skill.uri(),
        "frontmatter": { "name": skill.name, "description": skill.description() },
        "resources": [{
            "uri": skill.uri(),
            "digest": format!("sha256:{}", skill.sha256),
            "size": skill.body.len()
        }]
    })
}

pub(crate) fn as_resource(skill: &Skill) -> Value {
    json!({
        "uri": skill.uri(),
        "name": skill.name,
        "description": skill.description(),
        "mimeType": "text/markdown"
    })
}

pub(crate) fn contents(skill: &Skill) -> Value {
    json!({ "uri": skill.uri(), "mimeType": "text/markdown", "text": skill.body })
}

#[cfg(test)]
#[path = "mcp_skills_tests.rs"]
pub(crate) mod tests;
