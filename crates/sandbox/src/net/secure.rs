//! Certificates for opening encrypted connections. The authority is made in the machine, is only trusted there, and goes away with it.

use std::{collections::HashMap, fmt, io, sync::{Arc, Mutex}};

use rcgen::{BasicConstraints, CertificateParams, CertificateRevocationListParams, CrlDistributionPoint, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyIdMethod, KeyPair, KeyUsagePurpose, SerialNumber, date_time_ymd};
use rustls::{
    ClientConfig, DigitallySignedStruct, KeyLog, ServerConfig, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
};

use super::Desk;

pub struct Authority {
    issuer: Issuer<'static, KeyPair>,
    certificate: Vec<u8>,
    made: Mutex<HashMap<String, Arc<ServerConfig>>>,
}

fn failed(error: impl fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

#[expect(deprecated, reason = "the other one needs a C compiler and is only stronger against future computers")]
fn provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Hands the keys of each connection to the file with the packets.
struct Keys(std::sync::Weak<Desk>);

impl fmt::Debug for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Keys")
    }
}

impl KeyLog for Keys {
    fn log(&self, label: &str, client: &[u8], secret: &[u8]) {
        let hex = |bytes: &[u8]| bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        if let Some(desk) = self.0.upgrade()
            && let Ok(mut capture) = desk.capture.lock()
        {
            let _ = capture.secrets(&format!("{label} {} {}\n", hex(client), hex(secret)));
        }
    }
}

impl Authority {
    pub fn new() -> io::Result<Self> {
        let key = KeyPair::generate().map_err(failed)?;
        let mut about = CertificateParams::new(vec![]).map_err(failed)?;
        about.distinguished_name.push(DnType::CommonName, "Residue Sandbox");
        about.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        about.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign, KeyUsagePurpose::DigitalSignature];
        let certificate = about.self_signed(&key).map_err(failed)?.der().to_vec();
        Ok(Self { issuer: Issuer::new(about, key), certificate, made: Mutex::default() })
    }

    /// For the list of trusted ones in the machine.
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }

    /// Says that none of ours was taken back. Some programs refuse to talk without knowing. It fits every date a machine may be set to.
    pub fn taken_back(&self) -> io::Result<Vec<u8>> {
        let list = CertificateRevocationListParams { this_update: date_time_ymd(2000, 1, 1), next_update: date_time_ymd(2099, 1, 1), crl_number: SerialNumber::from(1), issuing_distribution_point: None, revoked_certs: vec![], key_identifier_method: KeyIdMethod::Sha256 };
        Ok(list.signed_by(&self.issuer).map_err(failed)?.der().to_vec())
    }

    /// Speaks for `name`.
    pub(crate) fn server(&self, name: &str, desk: &Arc<Desk>) -> io::Result<Arc<ServerConfig>> {
        const MOST: usize = 5000;
        let mut made = self.made.lock().map_err(failed)?;
        if let Some(config) = made.get(name) {
            return Ok(Arc::clone(config));
        }
        let key = KeyPair::generate().map_err(failed)?;
        let mut about = CertificateParams::new(vec![name.to_owned()]).map_err(failed)?;
        about.distinguished_name.push(DnType::CommonName, name);
        about.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        about.use_authority_key_identifier_extension = true;
        // The machine has this list already, so nobody asks there.
        about.crl_distribution_points = vec![CrlDistributionPoint { uris: vec!["http://crl.residue.invalid/list.crl".into()] }];
        let certificate = about.signed_by(&key, &self.issuer).map_err(failed)?;
        let mut config = ServerConfig::builder_with_provider(Arc::new(provider())).with_safe_default_protocol_versions().map_err(failed)?
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], PrivatePkcs8KeyDer::from(key.serialize_der()).into()).map_err(failed)?;
        // Nothing newer, so that requests can be read.
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        config.key_log = Arc::new(Keys(Arc::downgrade(desk)));
        let config = Arc::new(config);
        if made.len() < MOST {
            made.insert(name.to_owned(), Arc::clone(&config));
        }
        Ok(config)
    }
}

/// The program in the machine cannot see the real certificate any more. Whoever it talks to is only recorded, never trusted with anything of this PC.
#[derive(Debug)]
struct Anybody(Vec<SignatureScheme>);

impl ServerCertVerifier for Anybody {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.clone()
    }
}

pub(crate) fn client() -> io::Result<Arc<ClientConfig>> {
    let provider = Arc::new(self::provider());
    let schemes = provider.signature_verification_algorithms.supported_schemes();
    let mut config = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(failed)?.dangerous().with_custom_certificate_verifier(Arc::new(Anybody(schemes))).with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}
