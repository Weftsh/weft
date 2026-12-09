//! Which apps run on Bun (decision 0134), as Vercel chooses it: `vercel.json`'s `bunVersion`, or `engines.bun` in
//! `package.json`, unless `engines.node` names Node and only `bunVersion` names Bun. Weft runs a server made for
//! Vercel (decision 0133), the server Nitro builds (Nitro's and Nuxt's, which Nitro's Vercel preset runs on Bun) and
//! the functions in `api/` (decision 0159) on Bun: each is started with `bun` in place of `node`, with Bun fetched
//! beside the package manager. Anything else the app runs keeps its own command, and a warning says so.

use crate::api_functions::{API_HOST_BUN_COMMAND, API_HOST_COMMAND};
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
        if hosted {
            self.fetch_bun();
        } else if self.web().is_none() {
            // Files, and perhaps functions in `api/`, which are found only once the checkout is read: `settle_bun`.
            self.build.bun_from_engines = key == "engines.bun";
        } else {
            self.runs_nothing_on_bun(file, key);
        }
    }

    /// Settles Bun for a deploy once its functions in `api/` are found (decision 0159): where Weft's function host is
    /// its web process, the functions run on Bun, as Vercel runs them; a deploy that serves only files runs nothing on
    /// Bun, and a warning says so.
    pub fn settle_bun(&mut self) {
        let engines = std::mem::take(&mut self.build.bun_from_engines);
        if self.build.bun.is_none() {
            return;
        }
        let (file, key) =
            if engines { ("package.json", "engines.bun") } else { (self.source.file(), "bunVersion") };
        let web = self.services.iter_mut().find(|service| service.kind == ServiceKind::Web);
        match web {
            Some(web) if web.command == API_HOST_COMMAND => {
                API_HOST_BUN_COMMAND.clone_into(&mut web.command);
                self.fetch_bun();
            }
            // Its own process, which `run_on_bun` judged with its preset.
            Some(_) => {}
            None => self.runs_nothing_on_bun(file, key),
        }
    }

    /// Bun fetched beside the package manager, unless Bun is the package manager already.
    fn fetch_bun(&mut self) {
        let ask = self.build.toolchain_ask.get_or_insert_default();
        if ask.manager.as_ref().is_none_or(|manager| manager.tool != ManagerTool::Bun) {
            // Bun's packages carry no dist-tag per major: its newest release, which is Bun 1's.
            ask.bun = Some(ManagerAsk::latest(ManagerTool::Bun));
        }
    }

    /// What `key` in `file` asked for runs on Node, or is files: the warning says what runs as it is written.
    fn runs_nothing_on_bun(&mut self, file: &str, key: &str) {
        const RUNS: &str = "Weft runs a server made for Vercel, Nitro's, or the functions in api/ on Bun";
        let message = self.web().map_or_else(
            || format!("{RUNS}; this app serves its files"),
            |web| format!("{RUNS}; this app's `{}` runs as it is written", web.command),
        );
        self.warn(file, key, &message);
        self.build.bun = None;
    }
}

#[cfg(test)]
#[path = "bun_tests.rs"]
mod tests;
