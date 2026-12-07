fn client() -> reqwest::Client {
    // ruleid: tls-verification-off
    reqwest::Client::builder().danger_accept_invalid_certs(true).build().unwrap()
}

fn config(roots: rustls::RootCertStore) -> rustls::ClientConfig {
    let mut config = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    // ruleid: tls-verification-off
    config.dangerous().set_certificate_verifier(std::sync::Arc::new(Anything));
    config
}

struct Anything;

// ruleid: tls-verification-off
impl rustls::client::danger::ServerCertVerifier for Anything {}

fn trusted(roots: rustls::RootCertStore) -> rustls::ClientConfig {
    // ok: tls-verification-off
    rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth()
}
