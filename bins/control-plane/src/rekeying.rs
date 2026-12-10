//! A change of the secret key at the control plane (decision 0176): the check, before it serves, that it holds a key
//! every sealed value is under, and, once it has switched, the pass every half minute that seals again what is under
//! the key before. Two control planes passing at once each write a value once: the second's compare-and-set finds the
//! bytes it read gone, and leaves the value as the first sealed it.

use std::sync::Arc;
use std::time::Duration;

use weft_application::key_ring::{KeyPhase, KeyRing};
use weft_application::rekey::{Pass, Rekey, Tally};
use weft_ports::{SealedKind, SealedStoreError, Sealer};

use crate::secret_keys::{BEFORE, KEY, LOST, NEXT, SecretKeys};
use crate::state::{AppState, Stores};

/// How often a switched control plane seals again what is under the key before.
pub const PASS_EVERY: Duration = Duration::from_secs(30);

/// How the values of each kind stand under the keys a control plane holds.
pub type Standing = Vec<(SealedKind, Tally)>;

/// How the values of each kind stand under `ring`, read a page at a time.
pub async fn standing<S: Stores>(
    state: &AppState<S>,
    ring: &KeyRing<dyn Sealer>,
) -> Result<Standing, SealedStoreError> {
    use SealedKind::{Answers, BucketSecrets, CloudTokens, SshKeys, Variables};
    Ok(vec![
        (Variables, Rekey { values: state.env.as_ref(), ring }.tally(Variables).await?),
        (SshKeys, Rekey { values: state.servers.as_ref(), ring }.tally(SshKeys).await?),
        (CloudTokens, Rekey { values: state.clouds.as_ref(), ring }.tally(CloudTokens).await?),
        (BucketSecrets, Rekey { values: state.storage.as_ref(), ring }.tally(BucketSecrets).await?),
        (Answers, Rekey { values: state.idempotency.as_ref(), ring }.tally(Answers).await?),
    ])
}

/// One pass over every kind: what is under the key before, sealed again under the new one. A kind that cannot be read
/// is said and left for the next pass.
pub async fn pass<S: Stores>(state: &AppState<S>, ring: &KeyRing<dyn Sealer>) -> Vec<(SealedKind, Pass)> {
    use SealedKind::{Answers, BucketSecrets, CloudTokens, SshKeys, Variables};
    let passes = [
        (Variables, Rekey { values: state.env.as_ref(), ring }.pass(Variables).await),
        (SshKeys, Rekey { values: state.servers.as_ref(), ring }.pass(SshKeys).await),
        (CloudTokens, Rekey { values: state.clouds.as_ref(), ring }.pass(CloudTokens).await),
        (BucketSecrets, Rekey { values: state.storage.as_ref(), ring }.pass(BucketSecrets).await),
        (Answers, Rekey { values: state.idempotency.as_ref(), ring }.pass(Answers).await),
    ];
    let mut done = Vec::new();
    for (kind, passed) in passes {
        match passed {
            Ok(passed) => done.push((kind, passed)),
            Err(error) => eprintln!("secret key: {} are left for the next pass: {error}", kind.as_str()),
        }
    }
    done
}

/// A switched control plane's pass, every half minute for as long as it runs, saying what it sealed again.
pub async fn run<S: Stores>(state: AppState<S>, keys: Arc<SecretKeys>) {
    loop {
        let passes = pass(&state, &keys.sealer).await;
        let resealed: Vec<(SealedKind, usize)> =
            passes.iter().map(|(kind, passed)| (*kind, passed.resealed)).collect();
        if resealed.iter().any(|(_, count)| *count > 0) {
            eprintln!("secret key: sealed again under {}: {}", keys.sealer.using(), counted(&resealed));
        }
        tokio::time::sleep(PASS_EVERY).await;
    }
}

/// What a control plane says of its keys as it starts, or, when it holds no key some value is under and was not told
/// to let them go, why it does not start.
pub fn said(keys: &SecretKeys, standing: &[(SealedKind, Tally)]) -> Result<String, String> {
    let ring = &keys.sealer;
    let unopenable: Vec<(SealedKind, usize)> =
        standing.iter().map(|(kind, tally)| (*kind, tally.unopenable)).collect();
    let none_open = unopenable.iter().any(|(_, count)| *count > 0);
    if none_open && !keys.lost {
        return Err(format!(
            "{} sealed under no key this control plane holds, so it does not start: {}. Or set {LOST}=1 to start \
             without them: they stay as they are, unread (decision 0176)",
            are(&counted(&unopenable), &unopenable),
            fix(ring.phase())
        ));
    }
    let other = ring.ids().get(1).map(ToString::to_string).unwrap_or_default();
    let leaving: Vec<(SealedKind, usize)> =
        standing.iter().map(|(kind, tally)| (*kind, tally.leaving)).collect();
    let mut said = format!("values are sealed and keys signed under the secret key {}", ring.using());
    match ring.phase() {
        KeyPhase::Settled => {}
        KeyPhase::Accepting => said.push_str(&format!(
            "; {NEXT}'s key {other} is accepted beside it, for every control plane to hold before any switches"
        )),
        KeyPhase::Switched => said.push_str(&format!(
            "; {BEFORE}'s key {other} is accepted beside it until it is removed, and what is under it is sealed again \
             every {} s ({} now)",
            PASS_EVERY.as_secs(),
            counted(&leaving)
        )),
    }
    if none_open {
        said.push_str(&format!(
            "; {} under no key it holds, and stay as they are, unread, as {LOST} says",
            are(&counted(&unopenable), &unopenable)
        ));
    }
    Ok(said)
}

/// Which variable would open values under no key held, by where the control plane stands.
fn fix(phase: KeyPhase) -> String {
    match phase {
        KeyPhase::Settled => format!(
            "start it with the key they were sealed under in {BEFORE}, if a change of the key ended before the pass had \
             sealed them again, or in {KEY}, if this is not the key"
        ),
        KeyPhase::Accepting => format!("{KEY} is not the key they were sealed under: start it with that key"),
        KeyPhase::Switched => format!(
            "{BEFORE} is not the key they were sealed under: set it to that key, and the pass seals them again"
        ),
    }
}

/// "1 variable and 2 SSH keys", the kinds with none left out; "no values" when every count is none.
pub fn counted(counts: &[(SealedKind, usize)]) -> String {
    let named: Vec<String> = counts
        .iter()
        .filter(|(_, count)| *count > 0)
        .map(|(kind, count)| format!("{count} {}", noun(*kind, *count)))
        .collect();
    match named.as_slice() {
        [] => "no values".to_owned(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// "is" or "are", after counts said by `counted`.
fn are(said: &str, counts: &[(SealedKind, usize)]) -> String {
    let total: usize = counts.iter().map(|(_, count)| count).sum();
    format!("{said} {}", if total == 1 { "is" } else { "are" })
}

fn noun(kind: SealedKind, count: usize) -> &'static str {
    let (one, many) = match kind {
        SealedKind::Variables => ("variable", "variables"),
        SealedKind::SshKeys => ("SSH key", "SSH keys"),
        SealedKind::CloudTokens => ("cloud token", "cloud tokens"),
        SealedKind::BucketSecrets => ("bucket secret", "bucket secrets"),
        SealedKind::Answers => ("kept answer", "kept answers"),
    };
    if count == 1 { one } else { many }
}

#[cfg(test)]
#[path = "rekeying_tests.rs"]
mod tests;
