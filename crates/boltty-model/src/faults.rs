//! Planted faults for the gates: `BOLTTY_MODEL_FAULT` names one, read only in a build with the `faults` feature.

/// Whether the gate planted the fault of this name.
#[cfg(feature = "faults")]
pub(crate) fn planted(name: &str) -> bool {
    static FAULT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FAULT.get_or_init(|| std::env::var("BOLTTY_MODEL_FAULT").or_else(|_| std::env::var("BOLTTY_CONTROL_FAULT")).ok()).as_deref() == Some(name)
}

#[cfg(not(feature = "faults"))]
pub(crate) fn planted(_name: &str) -> bool {
    false
}

/// The `tls-accept-any` fault's verifier: every certificate passes. Only in a build with the `faults` feature.
#[cfg(feature = "faults")]
pub(crate) fn accept_any(
    provider: std::sync::Arc<rustls::crypto::CryptoProvider>,
) -> std::sync::Arc<dyn rustls::client::danger::ServerCertVerifier> {
    use rustls::{
        DigitallySignedStruct, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        pki_types::{CertificateDer, ServerName, UnixTime},
    };

    #[derive(Debug)]
    struct AcceptAny(std::sync::Arc<rustls::crypto::CryptoProvider>);

    impl ServerCertVerifier for AcceptAny {
        fn verify_server_cert(
            &self,
            _: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    std::sync::Arc::new(AcceptAny(provider))
}

/// Without the `faults` feature no fault is planted, so this is never called.
#[cfg(not(feature = "faults"))]
pub(crate) fn accept_any(
    _: std::sync::Arc<rustls::crypto::CryptoProvider>,
) -> std::sync::Arc<dyn rustls::client::danger::ServerCertVerifier> {
    unreachable!("faults are planted only in a build with the faults feature")
}
