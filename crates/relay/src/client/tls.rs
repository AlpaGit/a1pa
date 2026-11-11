//! `wss://`: rustls with ring and the webpki roots, HTTP/1.1 only (no HTTP/2 upgrade tricks
//! behind proxies). Without the `tls` feature (the relay binary), `wss://` is refused.

use tokio::net::TcpStream;

use super::ws::{DialError, Io};

#[cfg(feature = "tls")]
pub(crate) async fn wrap(host: String, tcp: TcpStream) -> Result<Box<dyn Io>, DialError> {
    use std::sync::{Arc, OnceLock};

    use rustls::pki_types::ServerName;
    use rustls::{ClientConfig, RootCertStore};
    use tokio_rustls::TlsConnector;

    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    let config = CONFIG
        .get_or_init(|| {
            let roots: RootCertStore = webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect();
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let mut config = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_root_certificates(roots)
                .with_no_client_auth();
            config.alpn_protocols = vec![b"http/1.1".to_vec()];
            Ok(Arc::new(config))
        })
        .clone()
        .map_err(DialError::Tls)?;
    let name = ServerName::try_from(host).map_err(|e| DialError::Tls(e.to_string()))?;
    let stream = TlsConnector::from(config)
        .connect(name, tcp)
        .await
        .map_err(|e| DialError::Tls(e.to_string()))?;
    Ok(Box::new(stream))
}

#[cfg(not(feature = "tls"))]
pub(crate) async fn wrap(_host: String, _tcp: TcpStream) -> Result<Box<dyn Io>, DialError> {
    Err(DialError::Tls("built without TLS".to_string()))
}
