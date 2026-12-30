//! The firewall table that can shut an address out of SSH, as the runtime service keeps it: it asks sshd for its ports
//! and has nft load the domain's rules for them. Neither gets longer than [`Programs::limit`] (decision 0217).

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use weft_domain::ssh::guard_rules::{
    SSH_GUARD_TABLE, guard_block, guard_removal, guard_rules, guard_unblock, guard_unblock_all,
};
use weft_domain::ssh::guesses::{BLOCK_LENGTH, Block};
use weft_domain::{IpNet, Timestamp};

/// How many changes nft is given at once: they are one argument of its, which the kernel holds to 128 KiB.
const AT_ONCE: usize = 256;

/// The programs the table takes, and the folder sshd does not answer without.
pub(crate) struct Programs {
    pub(crate) nft: PathBuf,
    pub(crate) sshd: PathBuf,
    /// sshd's privilege separation directory. Where systemd holds SSH's socket it is not there until somebody connects.
    pub(crate) sshd_folder: PathBuf,
    /// How long each may take.
    pub(crate) limit: Duration,
}

/// What this service knows of the table.
enum Known {
    /// Nothing: it has not touched it.
    Nothing,
    /// It loaded the table for these ports, and nft then listed its chain so.
    Loaded(BTreeSet<u16>, String),
    /// It tried to load or remove the table, and cannot say what is there.
    Unsure,
    /// It removed it.
    Gone,
}

pub(crate) struct Table {
    programs: Programs,
    known: Known,
    /// Whom this service blocked in it, and until when: `None` where it cannot say who is.
    blocked: Option<BTreeMap<IpNet, Timestamp>>,
    /// Whether sshd, as last asked, names no address beside a wrong password through keyboard-interactive.
    uncounted: bool,
}

impl Table {
    pub(crate) fn new(programs: Programs) -> Self {
        Self { programs, known: Known::Nothing, blocked: None, uncounted: false }
    }

    /// Whether this service has touched the table since it started.
    pub(crate) fn touched(&self) -> bool {
        !matches!(self.known, Known::Nothing)
    }

    /// Whether this service removed it.
    pub(crate) fn gone(&self) -> bool {
        matches!(self.known, Known::Gone)
    }

    /// Whether its rules are loaded, as far as this service knows.
    pub(crate) fn loaded(&self) -> bool {
        matches!(self.known, Known::Loaded(..))
    }

    /// Whether wrong passwords through keyboard-interactive are not counted here, as far as this service knows.
    pub(crate) fn uncounted(&self) -> bool {
        self.uncounted
    }

    /// Has the table there, for the ports sshd listens on now. One that is as it was loaded is only looked at. When sshd
    /// does not say its ports, whatever is there stays.
    pub(crate) fn keep(&mut self) -> Result<(), String> {
        let settings = self.programs.settings()?;
        self.uncounted = names_no_address(&settings);
        let ports = listened_on(&settings)?;
        if let Known::Loaded(before, chain) = &self.known {
            let there = self.programs.chain();
            if *before == ports && there.as_ref() == Ok(chain) {
                return Ok(());
            }
            if there.is_err() {
                // Somebody removed it, and who was blocked in it with it.
                self.blocked = None;
            }
        }
        let rules = guard_rules(&ports).ok_or("sshd names no port it listens on")?;
        self.known = Known::Unsure;
        self.programs.nft(&[&rules])?;
        let chain = self.programs.chain()?;
        tracing::info!(?ports, "the firewall table that guards SSH is loaded");
        self.known = Known::Loaded(ports, chain);
        Ok(())
    }

    /// Has `blocks` in the table and no others, each for what is left of its time at `now`. Only what changed is told to
    /// nft; where this service cannot say who is blocked, all of it is.
    pub(crate) fn hold(&mut self, blocks: &[Block], now: Timestamp) -> Result<(), String> {
        let wanted: BTreeMap<IpNet, Timestamp> =
            blocks.iter().map(|block| (block.address, block.until)).collect();
        let before = match self.blocked.take() {
            Some(before) => before,
            None => {
                self.change(&guard_unblock_all())?;
                BTreeMap::new()
            }
        };
        let over = before.keys().filter(|address| !wanted.contains_key(address));
        let mut changes: Vec<String> = over.map(|address| guard_unblock(address.network())).collect();
        for (address, until) in wanted.iter().filter(|(address, until)| before.get(address) != Some(until)) {
            // Never longer than a block lasts, also where the clock was set back since.
            changes.push(guard_block(address.network(), until.since(now).min(BLOCK_LENGTH)));
        }
        for some in changes.chunks(AT_ONCE) {
            self.change(&some.concat())?;
        }
        self.blocked = Some(wanted);
        Ok(())
    }

    /// Changes who is blocked. Where nft refuses, what is there is not known any more.
    fn change(&mut self, text: &str) -> Result<(), String> {
        self.programs.nft(&[text]).map(drop).inspect_err(|_| self.known = Known::Unsure)
    }

    /// Has no table there. Once it is removed, nothing is run for it again.
    pub(crate) fn remove(&mut self) -> Result<(), String> {
        self.uncounted = false;
        if matches!(self.known, Known::Gone) {
            return Ok(());
        }
        self.known = Known::Unsure;
        self.blocked = None;
        self.programs.nft(&[&guard_removal()])?;
        self.known = Known::Gone;
        Ok(())
    }
}

impl Programs {
    /// sshd's own reading of its settings.
    fn settings(&self) -> Result<String, String> {
        ensure_folder(&self.sshd_folder)?;
        run(&self.sshd, &["-T"], self.limit)
    }

    /// The table's rules as nft lists them, which no address in its sets changes; an error where there is no table.
    fn chain(&self) -> Result<String, String> {
        self.nft(&["list", "chain", "inet", SSH_GUARD_TABLE, "input"])
    }

    fn nft(&self, words: &[&str]) -> Result<String, String> {
        run(&self.nft, words, self.limit)
    }
}

/// The most of a program's output that is kept, its end: a journal can hold seven days of guesses.
const KEPT: u64 = 64 * 1024 * 1024;

/// What `program` prints, or why it did not end well within `limit`.
pub(crate) fn run(program: &Path, words: &[&str], limit: Duration) -> Result<String, String> {
    let name = program.file_name().unwrap_or_default().display();
    let ran =
        weft_os::output_at_most(Command::new(program).args(words), limit, KEPT).map_err(
            |error| match error.kind() {
                ErrorKind::NotFound => format!("{name} is not installed"),
                ErrorKind::TimedOut => error.to_string(),
                _ => format!("{name} did not run: {error}"),
            },
        )?;
    if ran.status.success() {
        return Ok(String::from_utf8_lossy(&ran.stdout).into_owned());
    }
    Err(format!("{name} failed ({}): {}", ran.status, weft_os::output::ending(&ran.stderr)))
}

/// Makes sshd's folder as the install does (`mkdir -p -m 0755`). One that is there is left as it is.
pub(crate) fn ensure_folder(folder: &Path) -> Result<(), String> {
    if folder.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)))
        .map_err(|error| format!("cannot make {}, which sshd needs: {error}", folder.display()))
}

/// Whether PAM's line of a wrong password through keyboard-interactive ends in a host name by these settings, so that the
/// domain's reader finds no address in it (`weft_domain::ssh::lines`, decision 2042).
fn names_no_address(settings: &str) -> bool {
    ["usedns yes", "usepam yes", "kbdinteractiveauthentication yes"]
        .iter()
        .all(|wanted| settings.lines().any(|line| line == *wanted))
}

/// The ports in the `listenaddress` lines of `sshd -T`. Its `port` lines will not do: with `ListenAddress 0.0.0.0:2222`
/// and no `Port` it says `port 22`, where it does not listen. A line that cannot be read fails them all: rules for some
/// of the ports would only look like a guard.
fn listened_on(settings: &str) -> Result<BTreeSet<u16>, String> {
    let ports = settings
        .lines()
        .filter_map(|line| line.strip_prefix("listenaddress "))
        .map(|address| {
            let port = address.split_whitespace().next().and_then(|at| at.rsplit_once(':'));
            port.and_then(|(_, port)| port.parse().ok())
                .ok_or_else(|| format!("sshd listens on `{address}`, which names no port"))
        })
        .collect::<Result<BTreeSet<u16>, String>>()?;
    if ports.is_empty() { Err("sshd does not say where it listens".to_owned()) } else { Ok(ports) }
}

#[cfg(test)]
#[path = "ssh_guard_rules_tests.rs"]
mod tests;
