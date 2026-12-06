//! Node from nodejs.org's dist: its `index.json` says which releases there are and which are LTS releases, each
//! release's `SHASUMS256.txt` what its archives must hash to (decision 0090).

use sha2::{Digest, Sha256};
use weft_domain::{NodeAsk, NodeRelease, Version, choose_node};
use weft_ports::{ToolchainError, ToolchainPart};

use crate::ServerToolchains;
use crate::fetch::{Got, host};
use crate::kept::discard;
use crate::mirror::hex;
use crate::unpack::unpack;

const TOOL: &str = "node";

/// The releases `index.json` lists for `platform` (`linux-x64`), pre-releases left out.
pub(crate) fn releases(index: &[u8], platform: &str) -> Result<Vec<NodeRelease>, String> {
    let index: serde_json::Value =
        serde_json::from_slice(index).map_err(|e| format!("its index is not JSON: {e}"))?;
    let releases = index.as_array().ok_or("its index is not a list of releases")?;
    Ok(releases
        .iter()
        .filter(|release| {
            let files = release.get("files").and_then(serde_json::Value::as_array);
            files.is_some_and(|files| files.iter().any(|file| file.as_str() == Some(platform)))
        })
        .filter_map(|release| {
            let version = Version::parse(release.get("version")?.as_str()?)?;
            let lts = release.get("lts").and_then(serde_json::Value::as_str).map(str::to_owned);
            Some(NodeRelease { version, lts })
        })
        .collect())
}

/// The sum `SHASUMS256.txt` gives for the file `name`.
pub(crate) fn sum_of<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(char::is_whitespace)?;
        (file.trim_start_matches([' ', '*']) == name).then_some(sum)
    })
}

impl ServerToolchains {
    /// The Node release `ask` chooses: one the server keeps when the ask allows only it, else from those published,
    /// else, when those cannot be read, from those the server keeps.
    pub(crate) fn choose_node(&self, ask: Option<&NodeAsk>) -> Result<NodeRelease, ToolchainError> {
        if let Some(version) = ask.and_then(NodeAsk::only).filter(|v| self.kept.has(TOOL, *v)) {
            return Ok(NodeRelease { version, lts: None });
        }
        let Some(dist) = &self.node_dist else {
            return self.choose_kept(ask, None);
        };
        let index = match self.fetcher.get(&format!("{dist}/index.json"), "Node's list of releases") {
            Ok(Got::Found(index)) => releases(&index, self.platform),
            Ok(Got::Missing) => Err(format!("{dist}/index.json has nothing")),
            Err(e) => Err(e.to_string()),
        };
        match index {
            Ok(published) => chosen(&published, ask),
            Err(why) => self.choose_kept(ask, Some(why)),
        }
    }

    /// The release `ask` chooses among those the server keeps; `unread` says why what is published was not read.
    fn choose_kept(
        &self,
        ask: Option<&NodeAsk>,
        unread: Option<String>,
    ) -> Result<NodeRelease, ToolchainError> {
        let kept: Vec<NodeRelease> =
            self.kept.versions(TOOL).into_iter().map(|(version, lts)| NodeRelease { version, lts }).collect();
        chosen(&kept, ask).map_err(|no| match unread {
            Some(why) => ToolchainError::Fetch { what: "Node's list of releases".to_owned(), why },
            None => ToolchainError::NoMatch(format!("{no} on this server, and WEFT_NODE_DIST is empty")),
        })
    }

    /// Node `release` on the server: kept from before, or fetched, checked and kept now.
    pub(crate) fn node(&self, release: &NodeRelease) -> Result<ToolchainPart, ToolchainError> {
        let version = release.version;
        let name = format!("Node {version}");
        if let Some(folder) = self.kept.take(TOOL, version)? {
            return Ok(ToolchainPart { name, folder, fetched_from: None });
        }
        let Some(dist) = &self.node_dist else {
            return Err(ToolchainError::NoMatch(format!(
                "{name} is not on this server, and WEFT_NODE_DIST is empty"
            )));
        };
        let file = format!("node-v{version}-{}.tar.gz", self.platform);
        let at = format!("{dist}/v{version}");
        let sums = self.fetcher.must(&format!("{at}/SHASUMS256.txt"), &format!("{name}'s SHASUMS256.txt"))?;
        let archive = self.fetcher.must(&format!("{at}/{file}"), &file)?;
        let sums = String::from_utf8_lossy(&sums);
        if sum_of(&sums, &file) != Some(hex(&Sha256::digest(&archive)).as_str()) {
            return Err(ToolchainError::Mismatch { what: file, against: "SHASUMS256.txt".to_owned() });
        }
        let staged = self.kept.staging(TOOL, version)?;
        if let Err(e) = unpack(&archive, &staged, &file) {
            discard(&staged);
            return Err(e);
        }
        let folder = self.kept.place(&staged, TOOL, version, release.lts.as_deref())?;
        Ok(ToolchainPart { name, folder, fetched_from: Some(host(dist)) })
    }
}

/// The release `ask` chooses among `releases`, with its codename.
fn chosen(releases: &[NodeRelease], ask: Option<&NodeAsk>) -> Result<NodeRelease, ToolchainError> {
    let version = choose_node(releases, ask).map_err(ToolchainError::NoMatch)?;
    let lts = releases.iter().find(|r| r.version == version).and_then(|r| r.lts.clone());
    Ok(NodeRelease { version, lts })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_releases_for_its_platform_and_leaves_pre_releases_out() {
        let index = br#"[
            {"version":"v27.0.0-alpha.0.2.0","lts":false,"files":["linux-x64"]},
            {"version":"v26.14.0","lts":"Lithium","files":["linux-arm64","linux-x64"]},
            {"version":"v26.12.1","lts":false,"files":["linux-x64"]},
            {"version":"v25.0.0","lts":false,"files":["osx-arm64-tar"]}
        ]"#;
        let found = releases(index, "linux-x64").unwrap();
        assert_eq!(
            found,
            [
                NodeRelease { version: Version::new(26, 14, 0), lts: Some("Lithium".to_owned()) },
                NodeRelease { version: Version::new(26, 12, 1), lts: None },
            ]
        );
        assert!(releases(b"{}", "linux-x64").is_err());
    }

    #[test]
    fn finds_a_files_sum_in_shasums256() {
        let sums = "aa11  node-v22.11.0-linux-arm64.tar.gz\nbb22  node-v22.11.0-linux-x64.tar.gz\ncc33 *node-v22.11.0.tar.gz\n";
        assert_eq!(sum_of(sums, "node-v22.11.0-linux-x64.tar.gz"), Some("bb22"));
        assert_eq!(sum_of(sums, "node-v22.11.0.tar.gz"), Some("cc33"));
        assert_eq!(sum_of(sums, "node-v22.11.0-linux-x64.tar.xz"), None);
    }
}
