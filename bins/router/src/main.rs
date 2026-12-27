//! `weft-router`: serve the builds on this server until stopped, or until the next release takes over (decision 0115).

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use weft_adapter_acme::AcmeAuthority;
use weft_router::duties::Duties;
use weft_router::handover::{self, Handed, Predecessor, Sockets};
use weft_router::lines::LinesLeaving;
use weft_router::stopping::DRAIN;
use weft_router::{Certificates, Config, Forwarder, HopKey, RouterState, Stop, UnixAgent};

/// jemalloc in place of the C library's allocator (decision 0103).
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

/// How often the router looks for apps idle past their limit.
const FREEZE_SWEEP: Duration = Duration::from_secs(15);
/// How often it looks for hosts that need a certificate, or a new one: often, so an app that has just moved here gets
/// its certificates within seconds (decision 0071). A look that finds nothing to ask for costs nothing, and a host
/// the authority refused is not asked for again until its wait,
/// which grows with each refusal in a row from 30 seconds to an hour, has passed.
const CERTIFICATE_CHECK: Duration = Duration::from_secs(10);
/// How often the router tells the agent how busy each app was.
const LOAD_REPORT: Duration = Duration::from_secs(1);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Before anything that may have something to say, a router taking over included.
    let lines = LinesLeaving::default();
    tracing::subscriber::set_global_default(weft_router::lines::subscriber(lines.clone()))?;
    // Then this, as the state holds each address to its part of these (decision 0204).
    weft_router::serving::raise_open_files();
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    lines.go_to(config.data_dir.join(weft_contracts::LINES_SOCKET));
    // Started to take over from the router before it (decision 0115): its sockets first, before anything else.
    let taken = match std::env::var_os(handover::TAKE_OVER) {
        Some(path) => {
            let taking = tokio::task::spawn_blocking(move || handover::take_over(Path::new(&path)));
            Some(taking.await?.map_err(anyhow::Error::msg)?)
        }
        None => None,
    };
    let (state, certificates) = state(&config)?;
    let (listener, tls, predecessor) = listeners(&config, certificates.is_some(), taken).await?;
    let sockets = Arc::new(Sockets::of(&listener, tls.as_ref())?);
    let (address, path) = (listener.local_addr()?, config.data_dir.display());
    tracing::info!(%address, %path, "weft router serves over HTTP");
    // Its duties beside answering: on at once, or once the router it took over from is done.
    let duties_on = Arc::new(watch::channel(predecessor.is_none()).0);
    let reports = Arc::new(Mutex::new(()));
    let mut duties = start_duties(&state, certificates.as_ref(), &duties_on, &reports);
    // Whether or not another router is on: each tells its own journal of its own lines.
    duties.start("dropped lines", lines.tell_of_dropped());
    hello(&state, predecessor.is_some()).await?;
    let (stopper, stop) = Stop::new();
    // Each app's calls inside its team's networks (decision 0167), on its port, from now until the router stops: one
    // taking over binds each port as the router before it lets go.
    duties.start("callers", weft_router::callers::keep(Arc::clone(&state), stop.clone()));
    let mut https = None;
    if let (Some(tls), Some(certificates)) = (tls, certificates) {
        tracing::info!(address = %tls.local_addr()?, "weft router serves over HTTPS");
        let serving = weft_router::https::serve_until(tls, Arc::clone(&state), certificates, stop.clone());
        https = Some(tokio::spawn(serving));
    }
    let mut plain =
        tokio::spawn(weft_router::serving::serve_until(listener, Arc::clone(&state), stop.clone()));
    if let Some(mut predecessor) = predecessor {
        predecessor.serving().map_err(anyhow::Error::msg)?;
        tracing::info!("weft router serving in place of the router before it");
        let (state, duties_on) = (Arc::clone(&state), Arc::clone(&duties_on));
        tokio::spawn(async move {
            predecessor.done().await;
            state.carry_on();
            duties_on.send_replace(true);
        });
    }
    // The next release is followed once the router before is done: never two last reports at once.
    let (exe, mut on) = (std::env::current_exe()?, duties_on.subscribe());
    let following = async move {
        let _on = on.wait_for(|on| *on).await;
        handover::follow(config.data_dir.clone(), exe, sockets).await
    };
    let why = tokio::select! {
        served = &mut plain => return Ok(served?),
        () = signalled() => Why::Asked,
        handed = following => Why::Handed(handed),
        ended = duties.first_ended() => Why::Failed(ended),
        () = ended(&mut https) => Why::Failed("its HTTPS listener ended".to_owned()),
    };
    // systemd stops the router with SIGTERM on every restart, and a router hands over to the next release: what is
    // in flight finishes, then what it counted is left for the next router to carry on from. A router whose duty or
    // listener ended stops the same way, for systemd to start it again.
    why.say();
    duties_on.send_replace(false);
    stopper.stop();
    let drained = async move {
        let _plain = plain.await;
        // One that ended has been waited for already.
        if let Some(https) = https.filter(|https| !https.is_finished()) {
            let _https = https.await;
        }
    };
    if tokio::time::timeout(DRAIN, drained).await.is_err() {
        tracing::warn!(seconds = DRAIN.as_secs(), "weft router stopping with requests still in flight");
    }
    {
        // A report under way is written first: one writer at a time.
        let _reporting = reports.lock().unwrap_or_else(PoisonError::into_inner);
        state.stopped(now_ms())?;
    }
    why.end().await
}

/// Why the router stops serving.
enum Why {
    /// systemd or a person asked it to (SIGTERM or SIGINT).
    Asked,
    /// The next release's router serves in its place.
    Handed(Handed),
    /// One of its duties or its HTTPS listener ended, which each does only once the router stops: before, it failed.
    Failed(String),
}

impl Why {
    /// Says why the router is stopping.
    fn say(&self) {
        match self {
            Self::Asked => tracing::info!("weft router stopping: answering what is in flight"),
            Self::Handed(handed) => {
                tracing::info!(pid = handed.pid, "weft router handed over: answering what is in flight");
            }
            Self::Failed(ended) => say_it_failed(ended),
        }
    }

    /// How the router leaves once it has stopped: once the next release has all it needs, or with why it failed.
    async fn end(self) -> anyhow::Result<()> {
        match self {
            Self::Asked => Ok(()),
            Self::Handed(handed) => {
                handed.done().await;
                Ok(())
            }
            Self::Failed(ended) => Err(anyhow::anyhow!("{ended}, so the router stops, to be started again")),
        }
    }
}

fn say_it_failed(ended: &str) {
    tracing::error!(error = ended, "weft router stopping: answering what is in flight");
}

/// Waits for the HTTPS listener to end; without one, for ever.
async fn ended(https: &mut Option<JoinHandle<()>>) {
    match https {
        Some(https) => {
            let _ended = https.await;
        }
        None => std::future::pending().await,
    }
}

/// The router's state, and its certificates when it serves HTTPS.
fn state(config: &Config) -> anyhow::Result<(Arc<RouterState>, Option<Arc<Certificates>>)> {
    let agent = UnixAgent::at(config.data_dir.join(weft_contracts::AGENT_SOCKET));
    let fetcher = weft_adapter_fetch::HttpImages::new()?;
    let mut state = RouterState::new(&config.data_dir)
        .with_scheme(&config.scheme)
        .with_agent(agent)
        .with_fetcher(fetcher)
        .with_trusted_proxies(config.trusted_proxies.clone())
        .with_forwarder(forwarder(config));
    // HTTPS with certificates issued here (decision 0018): the authority's challenges come in on the plain
    // listener, so it must be reachable on port 80. A test authority's root lets it ask for names a public
    // authority would not issue for, as the e2e stack's (decision 0101).
    let certificates = config.tls_listen.map(|_| {
        let certificates = Certificates::load(config.data_dir.join("certs"), authority(config));
        Arc::new(if config.acme_root.is_some() { certificates.asking_for_any_name() } else { certificates })
    });
    if let Some(certificates) = &certificates {
        state = state.with_tls(Arc::clone(certificates));
    }
    Ok((Arc::new(state), certificates))
}

/// Says hello to the agent. Idle previews freeze and wake through it (decision 0017), and it says what is frozen in
/// answer. A router taking over hears it before it serves, or gives the handover up.
async fn hello(state: &Arc<RouterState>, taking_over: bool) -> anyhow::Result<()> {
    if taking_over {
        let hello = tokio::time::timeout(handover::HELLO_WITHIN, state.say_hello()).await;
        hello.map_err(|_| {
            anyhow::anyhow!("the agent did not answer this router's hello: the router before it serves on")
        })
    } else {
        let hello = Arc::clone(state);
        tokio::spawn(async move { hello.say_hello().await });
        Ok(())
    }
}

/// The sockets the router serves on: those it took over, or its own.
async fn listeners(
    config: &Config,
    tls: bool,
    taken: Option<handover::Taken>,
) -> anyhow::Result<(TcpListener, Option<TcpListener>, Option<Predecessor>)> {
    let bind_tls = || async {
        match config.tls_listen {
            Some(address) if tls => Ok::<_, std::io::Error>(Some(TcpListener::bind(address).await?)),
            _ => Ok(None),
        }
    };
    let Some(taken) = taken else {
        return Ok((TcpListener::bind(config.listen).await?, bind_tls().await?, None));
    };
    let https = match taken.https.filter(|_| tls) {
        Some(https) => Some(TcpListener::from_std(https)?),
        None => bind_tls().await?,
    };
    Ok((TcpListener::from_std(taken.http)?, https, Some(taken.predecessor)))
}

/// What the router does beside answering, each while `on` says so: freezing idle apps, telling the agent how busy
/// each app was, and asking for certificates.
fn start_duties(
    state: &Arc<RouterState>,
    certificates: Option<&Arc<Certificates>>,
    on: &Arc<watch::Sender<bool>>,
    reports: &Arc<Mutex<()>>,
) -> Duties {
    let mut duties = Duties::default();
    let (sweep, mut sweeping) = (Arc::clone(state), on.subscribe());
    duties.start("freeze sweep", async move {
        loop {
            tokio::time::sleep(FREEZE_SWEEP).await;
            if sweeping.wait_for(|on| *on).await.is_err() {
                return;
            }
            sweep.freeze_idle_apps().await;
        }
    });
    // What it saw each second, for the agent, which scales each app's replicas from it (decision 0035). The report
    // writes files, so it is written on a thread of its own, never one that answers requests.
    let (reporting, mut reporting_on, reports) = (Arc::clone(state), on.subscribe(), Arc::clone(reports));
    duties.start("load report", async move {
        loop {
            tokio::time::sleep(LOAD_REPORT).await;
            if reporting_on.wait_for(|on| *on).await.is_err() {
                return;
            }
            let (state, reports) = (Arc::clone(&reporting), Arc::clone(&reports));
            let written = tokio::task::spawn_blocking(move || {
                let _reporting = reports.lock().unwrap_or_else(PoisonError::into_inner);
                state.report_load(now_ms())
            });
            match written.await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => tracing::error!(%error, "cannot write all of the load report"),
                Err(error) => tracing::error!(%error, "the load report stopped"),
            }
        }
    });
    if certificates.is_some() {
        let (issuing, mut issuing_on) = (Arc::clone(state), on.subscribe());
        duties.start("certificates", async move {
            loop {
                if issuing_on.wait_for(|on| *on).await.is_err() {
                    return;
                }
                issuing.issue_certificates().await;
                tokio::time::sleep(CERTIFICATE_CHECK).await;
            }
        });
    }
    duties
}

/// Now, in milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(at.as_millis()).unwrap_or(u64::MAX)
}

/// How this router reaches the one an app moved to (decision 0071): on its own ports, over HTTPS when it serves it,
/// checking certificates against the system's roots and a test authority's, if it trusts one.
fn forwarder(config: &Config) -> Forwarder {
    let plain = config.listen.port();
    let Some(tls) = config.tls_listen else { return Forwarder::plain(plain) };
    let mut roots = rustls::RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for error in &native.errors {
        tracing::warn!(%error, "a system certificate root could not be read");
    }
    roots.add_parsable_certificates(native.certs);
    if let Some(root) = &config.acme_root {
        match std::fs::read(root) {
            Ok(pem) => {
                let certs = rustls::pki_types::pem::PemObject::pem_slice_iter(&pem).filter_map(Result::ok);
                roots.add_parsable_certificates(
                    certs.collect::<Vec<rustls::pki_types::CertificateDer<'static>>>(),
                );
            }
            Err(error) => tracing::error!(path = %root.display(), %error, "cannot read WEFT_ACME_ROOT"),
        }
    }
    with_hop(Forwarder::tls(plain, tls.port(), roots), config)
}

/// `forwarder`, proving this router to the team's other routers with its own key (decision 0167), made once in the
/// data directory; without one, calls reach no app on another of the team's servers.
fn with_hop(forwarder: Forwarder, config: &Config) -> Forwarder {
    let path = config.data_dir.join(weft_contracts::ROUTER_KEY_FILE);
    let key = weft_adapter_crypto::RouterKey::kept_at(&path).map_err(|error| error.to_string());
    match key.and_then(|key| HopKey::of(&key)) {
        Ok(hop) => forwarder.with_hop(hop),
        Err(error) => {
            tracing::error!(
                error,
                "the router's key could not be kept, so calls reach no app on another server"
            );
            forwarder
        }
    }
}

/// The ACME authority certificates come from, with its account kept beside the builds.
fn authority(config: &Config) -> AcmeAuthority {
    let mut authority = AcmeAuthority::new(&config.acme_directory, config.data_dir.join("acme-account.json"));
    if let Some(root) = &config.acme_root {
        authority = authority.trusting(root);
    }
    if let Some(email) = &config.acme_email {
        authority = authority.with_contact(email);
    }
    authority
}

/// Waits for SIGTERM, as systemd stops a service, or SIGINT, as a terminal does.
async fn signalled() {
    let interrupted = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    let terminated = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        () = interrupted => {}
        () = terminated => {}
    }
}
