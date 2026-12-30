use crate::*;

#[derive(Clone, Debug)]
pub(crate) enum Backend {
    /// Local server over named pipe / Unix socket only; no HTTP requests.
    Local { endpoint: String },
    /// Remote server over REST/HTTPS.
    Remote {
        base: String,
        video_base: String,
        insecure: bool,
    },
}


impl Backend {
    pub(crate) fn is_local(&self) -> bool {
        matches!(self, Self::Local { .. })
    }
}


#[derive(Clone)]
pub(crate) struct AppConnection {
    pub(crate) backend: Backend,
    pub(crate) initial_album: String,
}


impl AppConnection {
    pub(crate) fn from_config(cfg: &config::AppConfig) -> Self {
        let backend = match cfg.app.mode {
            config::AppMode::Local => {
                let endpoint = cfg.server.endpoint.clone().unwrap_or_else(|| {
                    wepics_protocol::endpoint_for_port(
                        cfg.server.http_port,
                        Some(&cfg.path.runtime),
                    )
                });
                Backend::Local { endpoint }
            }
            config::AppMode::Remote => Backend::Remote {
                base: cfg.server.url.clone(),
                video_base: cfg.server.video_url.clone(),
                insecure: cfg.server.insecure,
            },
        };
        Self {
            backend,
            initial_album: cfg.app.album.clone(),
        }
    }
}


pub(crate) fn ipc_call<T>(endpoint: &str, method: wepics_protocol::Method) -> Result<T, String>
where
    T: for<'de> Deserialize<'de>,
{
    let request = wepics_protocol::Request::new(0, method);
    let response = wepics_protocol::call(endpoint, &request)?;
    response
        .into_result::<T>()
        .map_err(|err| format!("{} ({}): {}", err.code, err.status, err.message))
}


pub(crate) fn ipc_call_cancellable<T>(
    endpoint: &str,
    method: wepics_protocol::Method,
    cancel: &wepics_protocol::CancelHandle,
) -> Result<T, String>
where
    T: for<'de> Deserialize<'de>,
{
    let request = wepics_protocol::Request::new(0, method);
    let response = wepics_protocol::call_cancellable(endpoint, &request, cancel)?;
    response
        .into_result::<T>()
        .map_err(|err| format!("{} ({}): {}", err.code, err.status, err.message))
}

pub(crate) fn build_agent(insecure: bool) -> ureq::Agent {
    if !insecure {
        return ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(20))
            .build();
    }
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(NoVerifier))
        .with_no_client_auth();
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(20))
        .tls_config(Arc::new(config))
        .build()
}


#[derive(Debug)]
pub(crate) struct NoVerifier;


impl rustls::client::danger::ServerCertVerifier for NoVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}
