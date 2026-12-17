//! One request to a web address, and what its certificate says.
//!
//! The request is plain HTTP/1.1, asking the server to close the connection
//! once it has answered: it may go through an SSH channel as well as a socket
//! of this computer. Redirections are not followed, as their code says enough.

use std::{
    fmt,
    io::{self, ErrorKind},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Instant,
};

use jiff::Timestamp;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::ring,
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_rustls::TlsConnector;
use url::Url;

use crate::{Error, Result};

/// Enough for a health page; the rest is not read.
const MAX_ANSWER: usize = 256 * 1024;

/// Where a request goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Address {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    /// Path and query.
    target: String,
    /// The `Host` header.
    authority: String,
}

impl Address {
    pub fn parse(url: &str) -> Result<Self> {
        let invalid = || Error::Check(format!("{url} is not a web address"));
        let parsed = Url::parse(url.trim()).map_err(|_| invalid())?;
        let secure = match parsed.scheme() {
            "http" => false,
            "https" => true,
            _ => {
                return Err(Error::Check(
                    "Only http and https addresses can be checked".into(),
                ));
            }
        };
        let host = match parsed.host().ok_or_else(invalid)? {
            url::Host::Domain(name) => name.to_owned(),
            url::Host::Ipv4(address) => address.to_string(),
            url::Host::Ipv6(address) => address.to_string(),
        };
        let port = parsed.port_or_known_default().ok_or_else(invalid)?;
        let authority = match (parsed.host_str(), parsed.port()) {
            (Some(name), Some(port)) => format!("{name}:{port}"),
            (Some(name), None) => name.to_owned(),
            (None, _) => return Err(invalid()),
        };
        let target = match parsed.query() {
            Some(query) => format!("{}?{query}", parsed.path()),
            None => parsed.path().to_owned(),
        };
        Ok(Self {
            secure,
            host,
            port,
            target,
            authority,
        })
    }
}

/// What the server answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answer {
    pub code: u16,
    pub body: String,
    pub millis: u32,
}

/// The outcome of a request, and when the certificate of the server expires,
/// even when it could not be trusted.
#[derive(Debug)]
pub(crate) struct Probe {
    pub answer: Result<Answer>,
    pub certificate: Option<Timestamp>,
}

/// Sends a request on `stream`, already connected to the server.
pub(crate) async fn probe<S>(stream: S, address: &Address, started: Instant) -> Probe
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    if !address.secure {
        return Probe {
            answer: exchange(stream, address, started).await,
            certificate: None,
        };
    }
    let seen = Arc::new(Mutex::new(None));
    let connector = TlsConnector::from(Arc::new(client_config(seen.clone())));
    let answer = match ServerName::try_from(address.host.clone()) {
        Err(_) => Err(Error::Check(format!(
            "{} is not a valid name",
            address.host
        ))),
        Ok(name) => match connector.connect(name, stream).await {
            Ok(secured) => exchange(secured, address, started).await,
            Err(error) => Err(Error::Check(tls_failure(&error, &address.host))),
        },
    };
    let certificate = seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .and_then(|der: CertificateDer<'static>| expiry(&der));
    Probe {
        answer,
        certificate,
    }
}

async fn exchange<S>(mut stream: S, address: &Address, started: Instant) -> Result<Answer>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: Ops Manager\r\nAccept: */*\r\n\
         Connection: close\r\n\r\n",
        address.target, address.authority
    );
    stream.write_all(request.as_bytes()).await?;
    stream.flush().await?;
    let mut received = Vec::new();
    let mut buffer = [0; 16 * 1024];
    loop {
        let read = match stream.read(&mut buffer).await {
            Ok(read) => read,
            // Many servers close a TLS connection without saying goodbye.
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => 0,
            Err(error) if !received.is_empty() => {
                tracing::debug!("an answer was cut: {error}");
                0
            }
            Err(error) => return Err(error.into()),
        };
        received.extend_from_slice(&buffer[..read]);
        if read == 0 || received.len() >= MAX_ANSWER || is_complete(&received) {
            break;
        }
    }
    let millis = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    let (code, body) = parse_answer(&received)?;
    Ok(Answer { code, body, millis })
}

/// Whether the whole answer arrived, for servers that keep the connection.
fn is_complete(received: &[u8]) -> bool {
    let Some(end) = find(received, b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&received[..end]).to_ascii_lowercase();
    let body = &received[end + 4..];
    if head.contains("transfer-encoding: chunked") {
        return body.ends_with(b"0\r\n\r\n");
    }
    header(&head, "content-length")
        .and_then(|length| length.parse::<usize>().ok())
        .is_some_and(|length| body.len() >= length)
}

/// The status code and the text of an answer.
fn parse_answer(received: &[u8]) -> Result<(u16, String)> {
    let unexpected = || Error::Check("The server did not answer in HTTP".into());
    let end = find(received, b"\r\n\r\n").unwrap_or(received.len());
    let head = String::from_utf8_lossy(&received[..end]);
    let mut words = head.lines().next().unwrap_or_default().split_whitespace();
    if !words
        .next()
        .is_some_and(|version| version.starts_with("HTTP/"))
    {
        return Err(unexpected());
    }
    let code = words
        .next()
        .and_then(|code| code.parse().ok())
        .ok_or_else(unexpected)?;
    let body = received.get(end + 4..).unwrap_or_default();
    let body = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        unchunk(body)
    } else {
        body.to_vec()
    };
    Ok((code, String::from_utf8_lossy(&body).into_owned()))
}

/// Puts the pieces of a chunked body together, as far as they go.
fn unchunk(mut body: &[u8]) -> Vec<u8> {
    let mut whole = Vec::new();
    while let Some(end) = find(body, b"\r\n") {
        let size = String::from_utf8_lossy(&body[..end]);
        let size = size.split(';').next().unwrap_or_default().trim();
        let Ok(size) = usize::from_str_radix(size, 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        let start = end + 2;
        let stop = (start + size).min(body.len());
        whole.extend_from_slice(&body[start..stop]);
        body = body.get(stop + 2..).unwrap_or_default();
    }
    whole
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == name).then_some(value.trim())
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// A TLS configuration that trusts what this computer trusts, and keeps the
/// certificate of the server even when it is refused.
fn client_config(seen: Arc<Mutex<Option<CertificateDer<'static>>>>) -> ClientConfig {
    let provider = Arc::new(provider());
    let verifier = Arc::new(Recording {
        inner: system_verifier(),
        seen,
    });
    ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring supports the default protocol versions")
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth()
}

pub(crate) fn system_verifier() -> Arc<dyn ServerCertVerifier> {
    static VERIFIER: OnceLock<Arc<dyn ServerCertVerifier>> = OnceLock::new();
    VERIFIER
        .get_or_init(|| {
            let provider = Arc::new(provider());
            match rustls_platform_verifier::Verifier::new(provider) {
                Ok(verifier) => Arc::new(verifier),
                Err(error) => {
                    tracing::warn!("the certificates of this computer cannot be used: {error}");
                    Arc::new(Refusing)
                }
            }
        })
        .clone()
}

struct Recording {
    inner: Arc<dyn ServerCertVerifier>,
    seen: Arc<Mutex<Option<CertificateDer<'static>>>>,
}

impl fmt::Debug for Recording {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Recording")
    }
}

impl ServerCertVerifier for Recording {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(end_entity.clone().into_owned());
        self.inner
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// Trusts nothing, when the certificates of this computer cannot be read.
#[derive(Debug)]
struct Refusing;

impl ServerCertVerifier for Refusing {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Err(rustls::Error::InvalidCertificate(
            CertificateError::UnknownIssuer,
        ))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = provider().signature_verification_algorithms;
        rustls::crypto::verify_tls12_signature(message, cert, dss, &algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = provider().signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(message, cert, dss, &algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Ring has no post-quantum key exchange, which a health check can do
/// without; the alternative is much heavier to build.
#[allow(deprecated)]
pub(crate) fn provider() -> rustls::crypto::CryptoProvider {
    ring::default_provider()
}

fn expiry(der: &CertificateDer<'_>) -> Option<Timestamp> {
    let (_, certificate) = x509_parser::parse_x509_certificate(der).ok()?;
    Timestamp::from_second(certificate.validity().not_after.timestamp()).ok()
}

/// Why a secure connection failed, in words.
fn tls_failure(error: &io::Error, host: &str) -> String {
    let reason = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    match reason {
        Some(rustls::Error::InvalidCertificate(problem)) => match problem {
            CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
                "The certificate has expired".into()
            }
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
                format!("The certificate is not valid for {host}")
            }
            CertificateError::UnknownIssuer => {
                "The certificate is not signed by an authority this computer trusts".into()
            }
            CertificateError::Revoked => "The certificate was revoked".into(),
            other => format!("The certificate was refused: {other:?}"),
        },
        Some(other) => format!("The secure connection failed: {other}"),
        None => format!("The secure connection failed: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses() {
        let address = Address::parse(" https://shop.example.com/health?full=1 ").unwrap();
        assert!(address.secure);
        assert_eq!(
            (address.host.as_str(), address.port),
            ("shop.example.com", 443)
        );
        assert_eq!(address.target, "/health?full=1");
        assert_eq!(address.authority, "shop.example.com");

        let address = Address::parse("http://localhost:8080").unwrap();
        assert_eq!((address.port, address.target.as_str()), (8080, "/"));
        assert_eq!(address.authority, "localhost:8080");

        let address = Address::parse("http://[::1]:9100/metrics").unwrap();
        assert_eq!(address.host, "::1");

        assert!(Address::parse("ftp://example.com").is_err());
        assert!(Address::parse("example.com").is_err());
    }

    #[test]
    fn reads_answers() {
        let plain = b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 9\r\n\r\nunhealthy";
        assert!(is_complete(plain));
        assert_eq!(parse_answer(plain).unwrap(), (503, "unhealthy".into()));

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                        4\r\n{\"st\r\nb;x=1\r\natus\":\"ok\"}\r\n0\r\n\r\n";
        assert!(is_complete(chunked));
        assert_eq!(
            parse_answer(chunked).unwrap(),
            (200, "{\"status\":\"ok\"}".into())
        );

        assert!(!is_complete(
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhalf"
        ));
        assert!(parse_answer(b"SSH-2.0-OpenSSH_9.6\r\n").is_err());
    }
}
