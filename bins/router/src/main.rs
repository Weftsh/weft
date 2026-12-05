//! `weft-router`: serve the builds on this server until interrupted.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_acme::AcmeAuthority;
use weft_router::{Certificates, Config, Forwarder, RouterState, UnixAgent, router};

/// How often the router looks for apps idle past their limit.
const FREEZE_SWEEP: Duration = Duration::from_secs(15);
/// How often it looks for hosts that need a certificate, or a new one: often, so an app that has just moved here gets
/// its certificates within seconds (decision 0071). A look that finds nothing to ask for costs nothing, and a host
/// the authority refused is not asked for again for an hour.
const CERTIFICATE_CHECK: Duration = Duration::from_secs(10);
/// How often the router tells the agent how busy each app was.
const LOAD_REPORT: Duration = Duration::from_secs(1);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    let agent = UnixAgent::at(config.data_dir.join(weft_contracts::AGENT_SOCKET));
    let fetcher = weft_adapter_fetch::HttpImages::new()?;
    let mut state = RouterState::new(&config.data_dir)
        .with_scheme(&config.scheme)
        .with_agent(agent)
        .with_fetcher(fetcher)
        .with_trusted_proxies(config.trusted_proxies.clone())
        .with_forwarder(forwarder(&config));
    // HTTPS with certificates issued here (decision 0018): the authority's challenges come in on the plain
    // listener, so it must be reachable on port 80.
    let certificates = config
        .tls_listen
        .map(|_| Arc::new(Certificates::load(config.data_dir.join("certs"), authority(&config))));
    if let Some(certificates) = &certificates {
        state = state.with_tls(Arc::clone(certificates));
    }
    let state = Arc::new(state);
    // Idle previews freeze and wake through the agent (decision 0017): first learn what is frozen, then
    // look for idle apps every few seconds.
    let hello = Arc::clone(&state);
    tokio::spawn(async move { hello.say_hello().await });
    let sweep = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(FREEZE_SWEEP).await;
            sweep.freeze_idle_apps().await;
        }
    });
    // What it saw each second, for the agent, which scales each app's replicas from it (decision 0035).
    let reporting = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(LOAD_REPORT).await;
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            if let Err(error) = reporting.report_load(u64::try_from(at.as_millis()).unwrap_or(u64::MAX)) {
                eprintln!("cannot write load.json: {error}");
            }
        }
    });
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    eprintln!("weft router on http://{} serving {}", listener.local_addr()?, config.data_dir.display());
    if let (Some(address), Some(certificates)) = (config.tls_listen, certificates) {
        let tls = tokio::net::TcpListener::bind(address).await?;
        eprintln!("weft router on https://{}", tls.local_addr()?);
        tokio::spawn(weft_router::https::serve(tls, Arc::clone(&state), certificates));
        let issuing = Arc::clone(&state);
        tokio::spawn(async move {
            loop {
                issuing.issue_certificates().await;
                tokio::time::sleep(CERTIFICATE_CHECK).await;
            }
        });
    }
    // The visitor's address, for the X-Forwarded-For an app is told.
    let service = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

/// How this router reaches the one an app moved to (decision 0071): on its own ports, over HTTPS when it serves it,
/// checking certificates against the system's roots and a test authority's, if it trusts one.
fn forwarder(config: &Config) -> Forwarder {
    let plain = config.listen.port();
    let Some(tls) = config.tls_listen else { return Forwarder::plain(plain) };
    let mut roots = rustls::RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for error in &native.errors {
        eprintln!("a system certificate root could not be read: {error}");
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
            Err(error) => eprintln!("cannot read WEFT_ACME_ROOT {}: {error}", root.display()),
        }
    }
    Forwarder::tls(plain, tls.port(), roots)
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

async fn shutdown() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
