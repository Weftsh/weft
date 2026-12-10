//! The channel between a team's routers (decision 0167), which carries a call to an app on another of the team's
//! servers: TLS 1.3 on the port routers serve HTTPS on, asked for as `hop.weft.internal`. Each end proves itself with
//! its router's own key, in a certificate it signed itself, and each pins the other's to the key the routing table
//! lists for that server, so no authority is trusted, and a key the table does not list is refused in the handshake,
//! before a byte of the call is read.

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::ParsedCertificate;
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, Error, SignatureScheme};
use weft_adapter_crypto::RouterKey;

/// The name a router asks another for, by SNI, to reach the channel rather than an app.
pub(crate) const HOP_NAME: &str = "hop.weft.internal";

/// The header a call carries over the channel: the revision whose app made it, which the router it reaches believes
/// only from the server that runs that revision, by its own table.
pub(crate) const HOP_CALLER: &str = "x-weft-hop-caller";

/// The header a visitor's request carries over the channel when the router at an app's old server or an edge server
/// sends it on: the visitor's address, which the router it reaches believes only from a server its table says forwards
/// to it, by the key it proved itself with.
pub(crate) const HOP_VISITOR: &str = "x-weft-hop-visitor";

/// Beside `HOP_VISITOR`: `https` when the visitor came over TLS, else `http`.
pub(crate) const HOP_PROTO: &str = "x-weft-hop-proto";

/// What a router proves itself with in the channel: its key, and a certificate for `HOP_NAME` that holds it.
pub struct HopKey {
    certificate: CertificateDer<'static>,
    private_key: Vec<u8>,
    /// The key itself, which signs what this router says outside the channel (an edge server's PROXY header).
    key: RouterKey,
}

impl std::fmt::Debug for HopKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HopKey").finish_non_exhaustive()
    }
}

impl HopKey {
    /// The channel's certificate for `key`.
    pub fn of(key: &RouterKey) -> Result<Self, String> {
        let made = key.certificate(HOP_NAME)?;
        let certificate = CertificateDer::from(made.certificate);
        Ok(Self { certificate, private_key: made.private_key, key: key.clone() })
    }

    /// The public half of this router's key, as its agent reports it and the team's routing tables name it.
    pub(crate) fn public_key(&self) -> String {
        self.key.public_key()
    }

    /// `message` signed with this router's key.
    pub(crate) fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.key.sign(message)
    }

    fn private_key(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.private_key.clone()))
    }

    /// How this router reaches the one whose certificate must hold `pinned` (a SubjectPublicKeyInfo).
    pub(crate) fn client(&self, pinned: Vec<u8>) -> Result<rustls::ClientConfig, Error> {
        let provider = provider();
        let verifier =
            Pinned { allowed: vec![pinned], algorithms: provider.signature_verification_algorithms };
        // nosemgrep: tls-verification-off -- not off: `Pinned` takes only the key the table lists for that server
        let mut config = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_client_auth_cert(vec![self.certificate.clone()], self.private_key())?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(config)
    }

    /// How this router takes the channel from those whose certificates hold one of `allowed`.
    pub(crate) fn server(&self, allowed: Vec<Vec<u8>>) -> Result<rustls::ServerConfig, Error> {
        let provider = provider();
        let verifier = Pinned { allowed, algorithms: provider.signature_verification_algorithms };
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_client_cert_verifier(Arc::new(verifier))
            .with_single_cert(vec![self.certificate.clone()], self.private_key())?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(config)
    }
}

/// The SubjectPublicKeyInfo of the certificate a peer proved itself with, as the handshake checked it.
pub(crate) fn peer_key(certificates: Option<&[CertificateDer<'_>]>) -> Option<Vec<u8>> {
    let certificate = certificates?.first()?;
    let parsed = ParsedCertificate::try_from(certificate).ok()?;
    Some(parsed.subject_public_key_info().as_ref().to_vec())
}

/// The provider is named, not left to the process: two in the build would make the default panic.
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Takes a peer whose certificate holds one of `allowed`, and nothing else of it: not who signed it, not its name,
/// not its dates. The handshake's own signature then proves the peer holds that key.
#[derive(Debug)]
struct Pinned {
    allowed: Vec<Vec<u8>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl Pinned {
    fn check(&self, certificate: &CertificateDer<'_>) -> Result<(), Error> {
        let parsed = ParsedCertificate::try_from(certificate)?;
        let key = parsed.subject_public_key_info();
        if self.allowed.iter().any(|allowed| allowed.as_slice() == key.as_ref()) {
            Ok(())
        } else {
            Err(Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
        }
    }

    fn signed(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(message, certificate, signature, &self.algorithms)
    }
}

/// Never asked: the channel speaks TLS 1.3 alone.
fn no_tls12() -> Error {
    Error::General("the channel between routers speaks TLS 1.3 alone".to_owned())
}

// nosemgrep: tls-verification-off -- a pin, stricter than an authority: the table's key alone, proven by the handshake
impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check(end_entity).map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _certificate: &CertificateDer<'_>,
        _signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(no_tls12())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signed(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

impl ClientCertVerifier for Pinned {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check(end_entity).map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _certificate: &CertificateDer<'_>,
        _signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(no_tls12())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signed(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

#[cfg(test)]
#[path = "hop_tests.rs"]
mod tests;
