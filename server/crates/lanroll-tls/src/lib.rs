//! TLS for Lanroll.
//!
//! * The NAS has a long-term identity key (ECDSA P-256) and a self-signed
//!   certificate. Phones pin the SHA-256 fingerprint of its public key.
//! * A small certificate authority on the NAS (the *phone CA*) signs a client
//!   certificate for each paired phone's connection key.
//! * [`PairedPhoneVerifier`] accepts only certificates from the phone CA whose
//!   key is still on the paired list, so revoked phones fail the handshake.
//! * Only TLS 1.3 is offered.
#![forbid(unsafe_code)]

use std::fmt;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, PublicKeyData, SubjectPublicKeyInfo,
};
use rustls::client::danger::HandshakeSignatureValid;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{ServerConnection, WebPkiClientVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName as TlsDn, RootCertStore, ServerConfig, SignatureScheme};

/// Errors from the TLS layer.
#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    /// Certificate or key generation failed.
    #[error("certificate error: {0}")]
    Cert(#[from] rcgen::Error),
    /// rustls rejected the configuration.
    #[error("TLS configuration error: {0}")]
    Config(String),
    /// The public key a phone sent is not a valid ECDSA P-256 key.
    #[error("not a valid P-256 public key")]
    InvalidPublicKey,
    /// A stored key or certificate could not be read.
    #[error("could not read stored key material: {0}")]
    Load(String),
    /// File system error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// SHA-256 of a DER-encoded SubjectPublicKeyInfo.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
    /// Fingerprint of a DER-encoded SubjectPublicKeyInfo.
    pub fn of_spki(spki_der: &[u8]) -> Self {
        let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, spki_der);
        let mut out = [0u8; 32];
        out.copy_from_slice(digest.as_ref());
        Self(out)
    }

    /// Lowercase hex, as printed on recovery sheets and in QR codes.
    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({})", self.to_hex())
    }
}

/// Checks that `spki_der` is a well-formed ECDSA P-256 public key whose point is on the curve.
pub fn validate_p256_spki(spki_der: &[u8]) -> Result<(), TlsError> {
    let spki = SubjectPublicKeyInfo::from_der(spki_der).map_err(|_| TlsError::InvalidPublicKey)?;
    if spki.algorithm() != &PKCS_ECDSA_P256_SHA256 {
        return Err(TlsError::InvalidPublicKey);
    }
    p256::PublicKey::from_sec1_bytes(spki.der_bytes()).map_err(|_| TlsError::InvalidPublicKey)?;
    Ok(())
}

/// Checks an ECDSA P-256 / SHA-256 signature (ASN.1 DER encoded) made by the
/// key in `spki_der` over `message`. Used for approval signatures.
pub fn verify_p256_signature(spki_der: &[u8], message: &[u8], signature_der: &[u8]) -> bool {
    let Ok(spki) = SubjectPublicKeyInfo::from_der(spki_der) else {
        return false;
    };
    if spki.algorithm() != &PKCS_ECDSA_P256_SHA256 {
        return false;
    }
    aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1, spki.der_bytes())
        .verify(message, signature_der)
        .is_ok()
}

/// Extracts the DER SubjectPublicKeyInfo from a DER certificate.
pub fn spki_of_cert(cert_der: &[u8]) -> Option<Vec<u8>> {
    let (_, cert) = x509_parser::parse_x509_certificate(cert_der).ok()?;
    Some(cert.tbs_certificate.subject_pki.raw.to_vec())
}

fn write_private(path: &Path, contents: &[u8]) -> Result<(), TlsError> {
    let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(contents)?;
    Ok(())
}

fn read_pem_cert(path: &Path) -> Result<CertificateDer<'static>, TlsError> {
    let pem = fs::read_to_string(path)?;
    let parsed = x509_parser::pem::parse_x509_pem(pem.as_bytes())
        .map_err(|e| TlsError::Load(format!("{}: {e}", path.display())))?;
    Ok(CertificateDer::from(parsed.1.contents))
}

fn read_key(path: &Path) -> Result<KeyPair, TlsError> {
    let pem = zeroize::Zeroizing::new(fs::read_to_string(path)?);
    KeyPair::from_pem(&pem).map_err(|e| TlsError::Load(format!("{}: {e}", path.display())))
}

/// The NAS server's long-term TLS identity.
pub struct NasIdentity {
    cert: CertificateDer<'static>,
    key: KeyPair,
    fingerprint: Fingerprint,
}

impl fmt::Debug for NasIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NasIdentity").field("fingerprint", &self.fingerprint).finish_non_exhaustive()
    }
}

impl NasIdentity {
    /// Creates a new identity valid for the given host names / IP addresses.
    pub fn generate(names: &[String]) -> Result<Self, TlsError> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let mut params = CertificateParams::new(names.to_vec())?;
        params.distinguished_name = dn("Lanroll NAS");
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let cert = params.self_signed(&key)?.der().clone();
        let fingerprint = Fingerprint::of_spki(&key.subject_public_key_info());
        Ok(Self { cert, key, fingerprint })
    }

    /// Fingerprint phones pin.
    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// The DER certificate.
    pub fn cert_der(&self) -> &CertificateDer<'static> {
        &self.cert
    }

    /// Writes `nas.crt` and `nas.key` (mode 0600) into `dir`.
    pub fn save(&self, dir: &Path) -> Result<(), TlsError> {
        fs::write(dir.join("nas.crt"), pem("CERTIFICATE", &self.cert))?;
        write_private(&dir.join("nas.key"), self.key.serialize_pem().as_bytes())
    }

    /// Reads an identity written by [`NasIdentity::save`].
    pub fn load(dir: &Path) -> Result<Self, TlsError> {
        let cert = read_pem_cert(&dir.join("nas.crt"))?;
        let key = read_key(&dir.join("nas.key"))?;
        let fingerprint = Fingerprint::of_spki(&key.subject_public_key_info());
        if spki_of_cert(&cert).map(|s| Fingerprint::of_spki(&s)) != Some(fingerprint) {
            return Err(TlsError::Load("nas.crt does not match nas.key".into()));
        }
        Ok(Self { cert, key, fingerprint })
    }

    fn private_key(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.serialize_der()))
    }
}

/// The certificate authority that signs paired phones' client certificates.
pub struct PhoneCa {
    cert: CertificateDer<'static>,
    issuer: Issuer<'static, KeyPair>,
}

impl fmt::Debug for PhoneCa {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PhoneCa")
    }
}

fn dn(cn: &str) -> DistinguishedName {
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, cn);
    dn
}

fn pem(tag: &str, der: &[u8]) -> String {
    use base64::Engine;
    let body = base64::engine::general_purpose::STANDARD.encode(der);
    let mut out = format!("-----BEGIN {tag}-----\n");
    for chunk in body.as_bytes().chunks(64) {
        out.push_str(&String::from_utf8_lossy(chunk));
        out.push('\n');
    }
    out.push_str(&format!("-----END {tag}-----\n"));
    out
}

impl PhoneCa {
    fn params() -> CertificateParams {
        let mut params = CertificateParams::default();
        params.distinguished_name = dn("Lanroll phone CA");
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::DigitalSignature];
        params
    }

    /// Creates a new phone CA.
    pub fn generate() -> Result<Self, TlsError> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let params = Self::params();
        let cert = params.self_signed(&key)?.der().clone();
        Ok(Self { cert, issuer: Issuer::new(params, key) })
    }

    /// The CA certificate (DER).
    pub fn cert_der(&self) -> &CertificateDer<'static> {
        &self.cert
    }

    /// Writes `phone-ca.crt` and `phone-ca.key` (mode 0600) into `dir`.
    pub fn save(&self, dir: &Path, key_pem: &str) -> Result<(), TlsError> {
        fs::write(dir.join("phone-ca.crt"), pem("CERTIFICATE", &self.cert))?;
        write_private(&dir.join("phone-ca.key"), key_pem.as_bytes())
    }

    /// Creates a CA and saves it in one step (the key never leaves this function in memory).
    pub fn generate_and_save(dir: &Path) -> Result<Self, TlsError> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let key_pem = zeroize::Zeroizing::new(key.serialize_pem());
        let params = Self::params();
        let cert = params.self_signed(&key)?.der().clone();
        let ca = Self { cert, issuer: Issuer::new(params, key) };
        ca.save(dir, &key_pem)?;
        Ok(ca)
    }

    /// Reads a CA written by [`PhoneCa::generate_and_save`].
    pub fn load(dir: &Path) -> Result<Self, TlsError> {
        let cert = read_pem_cert(&dir.join("phone-ca.crt"))?;
        let key = read_key(&dir.join("phone-ca.key"))?;
        let issuer = Issuer::from_ca_cert_der(&cert, key)?;
        Ok(Self { cert, issuer })
    }

    /// Signs a client certificate for a phone's connection key.
    /// `spki_der` must be a valid P-256 public key (checked here).
    pub fn issue(&self, spki_der: &[u8], device_id: &str) -> Result<CertificateDer<'static>, TlsError> {
        validate_p256_spki(spki_der)?;
        let spki = SubjectPublicKeyInfo::from_der(spki_der).map_err(|_| TlsError::InvalidPublicKey)?;
        let mut params = CertificateParams::default();
        params.distinguished_name = dn(device_id);
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        Ok(params.signed_by(&spki, &self.issuer)?.der().clone())
    }
}

/// Answers "is this connection key still paired and not revoked?" during the handshake.
pub trait PhoneRegistry: Send + Sync + fmt::Debug {
    /// True only for an active (paired, not revoked) connection key.
    fn is_active(&self, fingerprint: &Fingerprint) -> bool;
}

/// Client-certificate verifier: phone CA signature **and** an active registry entry.
/// Connections without a certificate are allowed through the handshake so they can
/// reach the pairing and recovery endpoints; every other route rejects them.
#[derive(Debug)]
pub struct PairedPhoneVerifier {
    inner: Arc<dyn ClientCertVerifier>,
    registry: Arc<dyn PhoneRegistry>,
}

impl PairedPhoneVerifier {
    /// Builds a verifier trusting only `ca`.
    pub fn new(ca: &PhoneCa, registry: Arc<dyn PhoneRegistry>) -> Result<Self, TlsError> {
        let mut roots = RootCertStore::empty();
        roots.add(ca.cert_der().clone()).map_err(|e| TlsError::Config(e.to_string()))?;
        let inner = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider())
            .allow_unauthenticated()
            .build()
            .map_err(|e| TlsError::Config(e.to_string()))?;
        Ok(Self { inner, registry })
    }
}

impl ClientCertVerifier for PairedPhoneVerifier {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        false
    }

    fn root_hint_subjects(&self) -> &[TlsDn] {
        self.inner.root_hint_subjects()
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        let verified = self.inner.verify_client_cert(end_entity, intermediates, now)?;
        let spki =
            spki_of_cert(end_entity).ok_or_else(|| rustls::Error::General("unreadable client certificate".into()))?;
        if self.registry.is_active(&Fingerprint::of_spki(&spki)) {
            Ok(verified)
        } else {
            Err(rustls::Error::General("phone is not paired or has been revoked".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// The crypto provider Lanroll uses everywhere: aws-lc-rs, which prefers the
/// post-quantum hybrid key exchange X25519MLKEM768 and falls back to X25519.
pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

fn tls13_builder() -> Result<rustls::ConfigBuilder<ServerConfig, rustls::WantsVerifier>, TlsError> {
    ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| TlsError::Config(e.to_string()))
}

/// Server config for the phone port: TLS 1.3 only, paired-phone client auth.
pub fn phone_server_config(
    identity: &NasIdentity,
    ca: &PhoneCa,
    registry: Arc<dyn PhoneRegistry>,
) -> Result<Arc<ServerConfig>, TlsError> {
    let verifier = Arc::new(PairedPhoneVerifier::new(ca, registry)?);
    let mut config = tls13_builder()?
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![identity.cert.clone()], identity.private_key())
        .map_err(|e| TlsError::Config(e.to_string()))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// Server config for the admin port: TLS 1.3 only, no client certificates
/// (the admin signs in with the NAS's admin login instead).
pub fn admin_server_config(identity: &NasIdentity) -> Result<Arc<ServerConfig>, TlsError> {
    let mut config = tls13_builder()?
        .with_no_client_auth()
        .with_single_cert(vec![identity.cert.clone()], identity.private_key())
        .map_err(|e| TlsError::Config(e.to_string()))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// Fingerprint of the verified client certificate's key, if the phone presented one.
pub fn client_fingerprint(conn: &ServerConnection) -> Option<Fingerprint> {
    let cert = conn.peer_certificates()?.first()?;
    spki_of_cert(cert).map(|s| Fingerprint::of_spki(&s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct AllowAll(bool);
    impl PhoneRegistry for AllowAll {
        fn is_active(&self, _: &Fingerprint) -> bool {
            self.0
        }
    }

    fn phone_key() -> Result<KeyPair, rcgen::Error> {
        KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
    }

    #[test]
    fn identity_round_trips_and_detects_mismatch() -> Result<(), TlsError> {
        let dir = tempfile::tempdir()?;
        let id = NasIdentity::generate(&["lanroll.local".into()])?;
        id.save(dir.path())?;
        let mode = fs::metadata(dir.path().join("nas.key"))?.permissions();
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777, 0o600);
        let loaded = NasIdentity::load(dir.path())?;
        assert_eq!(loaded.fingerprint(), id.fingerprint());
        assert_eq!(loaded.cert_der(), id.cert_der());
        assert!(format!("{loaded:?}").contains(&id.fingerprint().to_hex()));

        let other = NasIdentity::generate(&["x.local".into()])?;
        fs::write(dir.path().join("nas.crt"), pem("CERTIFICATE", other.cert_der()))?;
        assert!(matches!(NasIdentity::load(dir.path()), Err(TlsError::Load(_))));

        fs::write(dir.path().join("nas.crt"), "not a cert")?;
        assert!(matches!(NasIdentity::load(dir.path()), Err(TlsError::Load(_))));
        fs::write(dir.path().join("nas.key"), "not a key")?;
        id.save(dir.path()).map(|_| ())?;
        fs::write(dir.path().join("nas.key"), "not a key")?;
        assert!(matches!(NasIdentity::load(dir.path()), Err(TlsError::Load(_))));
        assert!(matches!(NasIdentity::load(&dir.path().join("missing")), Err(TlsError::Io(_))));
        Ok(())
    }

    #[test]
    fn ca_round_trips_and_issues_client_certs() -> Result<(), TlsError> {
        let dir = tempfile::tempdir()?;
        let ca = PhoneCa::generate_and_save(dir.path())?;
        let loaded = PhoneCa::load(dir.path())?;
        assert_eq!(loaded.cert_der(), ca.cert_der());
        assert_eq!(format!("{loaded:?}"), "PhoneCa");
        let phone = phone_key()?;
        let spki = phone.subject_public_key_info();
        let cert = loaded.issue(&spki, "dev123")?;
        assert_eq!(spki_of_cert(&cert), Some(spki));
        assert!(PhoneCa::generate().is_ok());
        Ok(())
    }

    #[test]
    fn rejects_non_p256_and_malformed_keys() -> Result<(), TlsError> {
        let ca = PhoneCa::generate()?;
        let p384 = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P384_SHA384)?;
        let ed = KeyPair::generate_for(&rcgen::PKCS_ED25519)?;
        for bad in [p384.subject_public_key_info(), ed.subject_public_key_info(), b"garbage".to_vec(), Vec::new()] {
            assert!(matches!(ca.issue(&bad, "d"), Err(TlsError::InvalidPublicKey)));
        }
        // Right algorithm, point not on the curve.
        let mut spki = phone_key()?.subject_public_key_info();
        let last = spki.len() - 1;
        spki[last] ^= 0x01;
        assert!(matches!(validate_p256_spki(&spki), Err(TlsError::InvalidPublicKey)));
        assert!(spki_of_cert(b"nope").is_none());
        Ok(())
    }

    #[test]
    fn p256_signatures_verify_only_for_the_right_key_and_message() -> Result<(), TlsError> {
        use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
        let key = phone_key()?;
        let pkcs8 = key.serialize_der();
        let signer = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &pkcs8)
            .map_err(|e| TlsError::Load(e.to_string()))?;
        let rng = aws_lc_rs::rand::SystemRandom::new();
        let sig = signer.sign(&rng, b"approve").map_err(|e| TlsError::Load(e.to_string()))?;
        let spki = key.subject_public_key_info();
        assert!(verify_p256_signature(&spki, b"approve", sig.as_ref()));
        assert!(!verify_p256_signature(&spki, b"approve!", sig.as_ref()));
        assert!(!verify_p256_signature(&phone_key()?.subject_public_key_info(), b"approve", sig.as_ref()));
        assert!(!verify_p256_signature(b"junk", b"approve", sig.as_ref()));
        let p384 = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P384_SHA384)?;
        assert!(!verify_p256_signature(&p384.subject_public_key_info(), b"approve", sig.as_ref()));
        Ok(())
    }

    #[test]
    fn fingerprint_formats() {
        let f = Fingerprint::of_spki(b"abc");
        assert_eq!(f.to_hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(format!("{f:?}").starts_with("Fingerprint(ba78"));
    }

    #[test]
    fn provider_prefers_post_quantum_key_exchange() {
        let p = provider();
        assert_eq!(p.kx_groups.first().map(|g| g.name()), Some(rustls::NamedGroup::X25519MLKEM768));
    }

    #[test]
    fn server_configs_are_tls13_only() -> Result<(), TlsError> {
        let id = NasIdentity::generate(&["lanroll.local".into()])?;
        let ca = PhoneCa::generate()?;
        let phone = phone_server_config(&id, &ca, Arc::new(AllowAll(true)))?;
        let admin = admin_server_config(&id)?;
        for cfg in [phone, admin] {
            assert_eq!(cfg.alpn_protocols, vec![b"http/1.1".to_vec()]);
            let conn = ServerConnection::new(cfg).map_err(|e| TlsError::Config(e.to_string()))?;
            assert!(client_fingerprint(&conn).is_none());
        }
        Ok(())
    }

    #[test]
    fn verifier_checks_ca_and_registry() -> Result<(), TlsError> {
        let ca = PhoneCa::generate()?;
        let other_ca = PhoneCa::generate()?;
        let phone = phone_key()?;
        let good = ca.issue(&phone.subject_public_key_info(), "d1")?;
        let foreign = other_ca.issue(&phone.subject_public_key_info(), "d1")?;
        let now = UnixTime::now();

        let active = PairedPhoneVerifier::new(&ca, Arc::new(AllowAll(true)))?;
        assert!(active.offer_client_auth());
        assert!(!active.client_auth_mandatory());
        assert!(!active.root_hint_subjects().is_empty());
        assert!(!active.supported_verify_schemes().is_empty());
        assert!(active.verify_client_cert(&good, &[], now).is_ok());
        assert!(active.verify_client_cert(&foreign, &[], now).is_err());

        let revoked = PairedPhoneVerifier::new(&ca, Arc::new(AllowAll(false)))?;
        let err = revoked.verify_client_cert(&good, &[], now).err().map(|e| e.to_string());
        assert!(err.is_some_and(|e| e.contains("revoked")));
        Ok(())
    }

    #[test]
    fn error_messages_render() {
        assert!(TlsError::Config("c".into()).to_string().contains('c'));
        assert!(TlsError::InvalidPublicKey.to_string().contains("P-256"));
        assert!(TlsError::Load("l".into()).to_string().contains('l'));
        assert!(TlsError::Cert(rcgen::Error::CouldNotParseCertificate).to_string().contains("certificate"));
    }
}
