//! Test helpers: a simulated phone and a TLS client that behaves like the apps
//! (pins the NAS key, presents the connection-key certificate, TLS 1.3).
//!
//! The simulated phone keeps its keys in software. Real phones keep them in the
//! Secure Enclave / StrongBox; the protocol is the same.
#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use lanroll_tls::Fingerprint;
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};

/// Any error, for test convenience.
pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// A simulated phone: a connection key, an approval key and (once paired) a certificate.
pub struct Phone {
    /// Signs TLS handshakes.
    pub connection: KeyPair,
    /// Signs approvals.
    pub approval: KeyPair,
    /// Client certificate from pairing.
    pub cert: Option<CertificateDer<'static>>,
}

impl Phone {
    /// A new phone with fresh keys.
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            connection: KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?,
            approval: KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?,
            cert: None,
        })
    }

    /// Body for `POST /v1/pair`.
    pub fn pair_body(&self, code: &str, name: &str) -> serde_json::Value {
        serde_json::json!({
            "pairing_secret": code,
            "device_name": name,
            "connection_pubkey": B64.encode(self.connection.subject_public_key_info()),
            "approval_pubkey": B64.encode(self.approval.subject_public_key_info()),
        })
    }

    /// Stores the certificate from a pairing response.
    pub fn accept_pairing(&mut self, response: &serde_json::Value) -> Result<(), Error> {
        let b64 = response["client_cert"].as_str().ok_or("no client_cert in response")?;
        self.cert = Some(CertificateDer::from(B64.decode(b64)?));
        Ok(())
    }

    /// Signs one request with the approval key (what Face ID unlocks on a real phone).
    pub fn sign_approval(&self, method: &str, path: &str, body: &[u8], nonce: &str) -> Result<String, Error> {
        use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
        let signer = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &self.approval.serialize_der())
            .map_err(|e| e.to_string())?;
        let message = lanroll_core::approvals::approval_message(method, path, body, nonce);
        let sig = signer.sign(&aws_lc_rs::rand::SystemRandom::new(), &message).map_err(|e| e.to_string())?;
        Ok(B64.encode(sig.as_ref()))
    }

    /// A client that presents this phone's certificate.
    pub fn client(&self, addr: SocketAddr, pin: Fingerprint) -> Result<Client, Error> {
        let cert = self.cert.clone().ok_or("phone is not paired")?;
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.connection.serialize_der()));
        Ok(Client::new(addr, pin).with_identity(cert, key))
    }
}

/// An HTTP response.
#[derive(Debug)]
pub struct Response {
    /// Status code.
    pub status: u16,
    /// Response headers.
    pub headers: hyper::HeaderMap,
    /// Body bytes.
    pub body: Vec<u8>,
}

impl Response {
    /// The body as JSON.
    pub fn json(&self) -> Result<serde_json::Value, Error> {
        Ok(serde_json::from_slice(&self.body)?)
    }
}

/// Which TLS versions a test client offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Versions {
    /// TLS 1.3 only, like the real apps.
    Tls13,
    /// TLS 1.2 only, to prove the server refuses it.
    Tls12,
}

/// A TLS client pinned to one NAS key fingerprint.
pub struct Client {
    addr: SocketAddr,
    pin: Fingerprint,
    identity: Option<(CertificateDer<'static>, PrivateKeyDer<'static>)>,
    versions: Versions,
    extra_headers: Vec<(String, String)>,
}

impl Client {
    /// A client without a certificate (like an unpaired phone, or the admin's browser).
    pub fn new(addr: SocketAddr, pin: Fingerprint) -> Self {
        Self { addr, pin, identity: None, versions: Versions::Tls13, extra_headers: vec![] }
    }

    /// Presents this certificate and key.
    pub fn with_identity(mut self, cert: CertificateDer<'static>, key: PrivateKeyDer<'static>) -> Self {
        self.identity = Some((cert, key));
        self
    }

    /// Offers only these TLS versions.
    pub fn with_versions(mut self, versions: Versions) -> Self {
        self.versions = versions;
        self
    }

    /// Adds a header to every request.
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.extra_headers.push((name.into(), value.into()));
        self
    }

    fn tls_config(&self) -> Result<Arc<ClientConfig>, Error> {
        let provider = lanroll_tls::provider();
        let version: &'static rustls::SupportedProtocolVersion = match self.versions {
            Versions::Tls13 => &rustls::version::TLS13,
            Versions::Tls12 => &rustls::version::TLS12,
        };
        let builder = ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[version])?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedNas { pin: self.pin, provider }));
        let mut config = match &self.identity {
            Some((cert, key)) => builder.with_client_auth_cert(vec![cert.clone()], key.clone_key())?,
            None => builder.with_no_client_auth(),
        };
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }

    /// Opens a TLS connection and sends one request.
    pub async fn request(&self, method: &str, path: &str, body: Option<&serde_json::Value>) -> Result<Response, Error> {
        let bytes = match body {
            Some(v) => serde_json::to_vec(v)?,
            None => Vec::new(),
        };
        self.request_raw(method, path, bytes, &[]).await
    }

    /// Like [`Client::request`] with raw bytes and extra headers.
    pub async fn request_raw(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
        headers: &[(&str, &str)],
    ) -> Result<Response, Error> {
        let connector = tokio_rustls::TlsConnector::from(self.tls_config()?);
        let tcp = tokio::net::TcpStream::connect(self.addr).await?;
        let tls = connector.connect(ServerName::try_from("lanroll.local")?, tcp).await?;
        let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls)).await?;
        tokio::spawn(conn);

        let mut builder = hyper::Request::builder().method(method).uri(path).header("host", "lanroll.local");
        if !body.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        for (k, v) in self.extra_headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).chain(headers.iter().copied()) {
            builder = builder.header(k, v);
        }
        let response = sender.send_request(builder.body(Full::new(Bytes::from(body)))?).await?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await?.to_bytes().to_vec();
        Ok(Response { status, headers, body })
    }

    /// GET with JSON response.
    pub async fn get(&self, path: &str) -> Result<Response, Error> {
        self.request("GET", path, None).await
    }

    /// POST with JSON body.
    pub async fn post(&self, path: &str, body: &serde_json::Value) -> Result<Response, Error> {
        self.request("POST", path, Some(body)).await
    }
}

/// Basic-auth header value.
pub fn basic_auth(user: &str, password: &str) -> String {
    format!("Basic {}", B64.encode(format!("{user}:{password}")))
}

/// Accepts exactly one server key: the pinned NAS fingerprint. Never uses system CAs.
#[derive(Debug)]
struct PinnedNas {
    pin: Fingerprint,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for PinnedNas {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let spki = lanroll_tls::spki_of_cert(end_entity)
            .ok_or(rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
        if Fingerprint::of_spki(&spki) == self.pin {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}
