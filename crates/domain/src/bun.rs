//! Which apps run on Bun (decision 0134), as Vercel chooses it: `vercel.json`'s `bunVersion`, or `engines.bun` in
//! `package.json`, unless `engines.node` names Node and only `bunVersion` names Bun. Weft runs a server made for
//! Vercel (decision 0133) and the server Nitro builds (Nitro's and Nuxt's, which Nitro's Vercel preset runs on Bun)
//! on Bun: each is started with `bun` in place of `node`, with Bun fetched beside the package manager. Anything else
//! the app runs keeps its own command, and a warning says so.

use crate::deploy_spec::{DeploySpec, ServiceKind};
use crate::preset::{NITRO_SERVER, SERVER_HOST};
use crate::toolchain::{ManagerAsk, ManagerTool};
use crate::version_range::Range;

/// The one major line of Bun Vercel runs (`bun1.x`).
pub const BUN_MAJOR: u64 = 1;

/// The Bun major `text` asks for (`1.x`, `^1.2`, `>=1`), as Vercel reads `bunVersion` and `engines.bun`: an npm range
/// that allows a release of Bun 1. Weft runs Bun's newest release, as Vercel's `bun1.x` runtime does. The error says
/// why in words.
pub fn bun_major(text: &str) -> Result<u64, String> {
    let range = Range::parse(text).map_err(|error| error.to_string())?;
    if range.allows_major(BUN_MAJOR) {
        Ok(BUN_MAJOR)
    } else {
        Err(format!("`{}` allows no release of Bun 1, the only Bun Vercel and Weft run", text.trim()))
    }
}

impl DeploySpec {
    /// Runs the app on Bun where it asks to, once its preset has filled it in: `engines` is `engines.bun`'s major,
    /// and the config's `bunVersion` is already in `build.bun`. `build.bun` keeps the Bun it runs on, or none.
    pub(crate) fn run_on_bun(&mut self, engines: Option<u64>) {
        let config = self.build.bun;
        let engines_node = self
            .build
            .toolchain_ask
            .as_ref()
            .and_then(|ask| ask.node.as_ref())
            .is_some_and(|node| node.from == "engines.node");
        let file = self.source.file();
        let (asked, key) = match (engines, config) {
            (Some(_), Some(_)) => (config, "bunVersion"),
            (None, Some(_)) if !engines_node => (config, "bunVersion"),
            (None, Some(_)) => {
                let why = "`engines.node` in package.json names Node, so the app runs on Node, as on Vercel";
                self.warn(file, "bunVersion", why);
                (None, "bunVersion")
            }
            (Some(_), None) if engines_node => {
                let why = "`engines` names both Node and Bun, so the app runs on Node, as on Vercel; \
                           `bunVersion` in vercel.json runs it on Bun";
                self.warn("package.json", "engines.bun", why);
                (None, "engines.bun")
            }
            (asked, None) => (asked, "engines.bun"),
        };
        self.build.bun = asked;
        if asked.is_none() {
            return;
        }
        let file = if key == "engines.bun" { "package.json" } else { file };
        let mut hosted = false;
        for service in self.services.iter_mut().filter(|service| service.kind == ServiceKind::Web) {
            if let Some(rest) = service
                .command
                .strip_prefix("node ")
                .filter(|rest| rest.starts_with(SERVER_HOST) || *rest == NITRO_SERVER)
            {
                service.command = format!("bun {rest}");
                hosted = true;
            }
        }
        if !hosted {
            let runs = self.web().map(|web| format!("`{}`", web.command));
            let message = runs.map_or_else(
                || "Weft runs a server made for Vercel, or Nitro's, on Bun; this app serves its files".to_owned(),
                |runs| {
                    format!(
                        "Weft runs a server made for Vercel, or Nitro's, on Bun; this app's {runs} runs as it is \
                         written"
                    )
                },
            );
            self.warn(file, key, &message);
            self.build.bun = None;
            return;
        }
        let ask = self.build.toolchain_ask.get_or_insert_default();
        if ask.manager.as_ref().is_none_or(|manager| manager.tool != ManagerTool::Bun) {
            // Bun's packages carry no dist-tag per major: its newest release, which is Bun 1's.
            ask.bun = Some(ManagerAsk::latest(ManagerTool::Bun));
        }
    }
}

#[cfg(test)]
#[path = "bun_tests.rs"]
mod tests;
