//! What a build served from its checkout (a static site with no output directory) never serves, at any
//! depth: what Vercel never uploads, its default ignore list (version control, caches, dependencies, editor
//! and OS litter, local env files), and, Weft's own additions, every `.env` file and the `.weft` folder the agent
//! writes the function host in. On Vercel those files never
//! reach the server; on Weft the checkout is on the server, `.git` included, so the router must refuse them.

/// Names refused wherever they appear in a path.
const NAMES: [&str; 22] = [
    ".hg",
    ".git",
    ".gitmodules",
    ".svn",
    ".cache",
    ".next",
    ".now",
    ".vercel",
    ".npmignore",
    ".dockerignore",
    ".gitignore",
    ".DS_Store",
    ".lock-wscript",
    ".venv",
    "npm-debug.log",
    "config.gypi",
    "node_modules",
    "__pycache__",
    "venv",
    "CVS",
    ".env",
    // Weft's own: the function host and what it reads, beside a build (decision 0135).
    ".weft",
];

/// Whether a path segment (already percent-decoded) names something a checkout never serves.
pub fn never_served(segment: &str) -> bool {
    NAMES.contains(&segment)
        // `.env.local`, `.env.production`, `.env.production.local`: Vercel ignores the local ones; Weft
        // refuses them all, since none is meant for a browser.
        || segment.starts_with(".env.")
        || (segment.starts_with('.') && segment.ends_with(".swp"))
        || segment.starts_with(".wafpicke-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_version_control_dependencies_and_env_files() {
        for segment in [
            ".git",
            ".hg",
            ".svn",
            ".gitignore",
            "node_modules",
            ".env",
            ".env.local",
            ".env.production",
            ".env.production.local",
            ".index.html.swp",
            ".DS_Store",
            ".vercel",
        ] {
            assert!(never_served(segment), "{segment}");
        }
    }

    #[test]
    fn serves_everything_else_including_well_known() {
        for segment in [".well-known", "index.html", "git", "env", "environment.js", ".github", "app.swp"] {
            assert!(!never_served(segment), "{segment}");
        }
    }
}
