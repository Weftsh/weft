//! The guard of a contract case run in a real account (decision 0125): what the case made and has not removed is
//! removed when it ends, however it ended. Built with every test run, so the stand-ins prove it on every push and
//! not only where a server it leaves costs money.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use weft_domain::MachineId;
use weft_ports::{ComputeProvider, ProviderError};
use weft_testkit::compute_provider::Made;

/// What a case made and has not removed, removed when the case ends, however it ended.
pub(crate) struct Leftovers<P: ComputeProvider + Clone + Send + 'static> {
    provider: P,
    token: String,
    tag: String,
    made: Arc<Mutex<Made>>,
}

impl<P: ComputeProvider + Clone + Send + 'static> Leftovers<P> {
    /// The guard of what `made` holds, and of any server the provider lists under `tag`.
    pub(crate) fn new(provider: P, token: &str, tag: &str, made: Arc<Mutex<Made>>) -> Self {
        Self { provider, token: token.to_owned(), tag: tag.to_owned(), made }
    }
}

impl<P: ComputeProvider + Clone + Send + 'static> Drop for Leftovers<P> {
    fn drop(&mut self) {
        let (provider, token, tag) = (self.provider.clone(), self.token.clone(), self.tag.clone());
        let made = self.made.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let (named, swept) = (
            tag.clone(),
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                runtime.block_on(sweep(&provider, &token, &tag, made))
            }),
        );
        match swept.join() {
            Ok(left) if left.is_empty() => {}
            Ok(left) => eprintln!("LEFT IN THE ACCOUNT, remove by hand: {left:?}"),
            Err(_) => eprintln!("LEFT IN THE ACCOUNT, perhaps: look for servers and addresses named {named}"),
        }
    }
}

/// Removes a case's addresses, then its servers and any other the provider lists under its tag, and says what is
/// still there.
async fn sweep<P: ComputeProvider>(provider: &P, token: &str, tag: &str, made: Made) -> Vec<String> {
    let mut left = Vec::new();
    for id in made.addresses {
        if !patiently(|| provider.delete_address(token, &id)).await {
            left.push(format!("address {id}"));
        }
    }
    let mut servers = made.servers;
    match provider.list(token, tag).await {
        Ok(listed) => {
            let others: Vec<MachineId> =
                listed.into_iter().map(|machine| machine.id).filter(|id| !servers.contains(id)).collect();
            servers.extend(others);
        }
        Err(said) => {
            left.push(format!("any server tagged {tag}: the provider would not list them ({said:?})"));
        }
    }
    for id in servers {
        if !patiently(|| provider.destroy(token, &id)).await {
            left.push(format!("server {id}"));
        }
    }
    left
}

/// A removal asked until it is done or there is nothing to remove, for up to five minutes: a provider may refuse to
/// remove a server, or an address routed to one, while it is still making that server.
async fn patiently<F: Future<Output = Result<(), ProviderError>>>(remove: impl Fn() -> F) -> bool {
    // ast-grep-ignore: test-wait-counted-in-looks -- no test: how often a provider is asked again.
    for _ in 0..30 {
        match remove().await {
            Ok(()) | Err(ProviderError::NotFound(_)) => return true,
            Err(said) => {
                eprintln!("removal refused, asking again in 10 s: {said:?}");
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        }
    }
    false
}
