//! Asks web services, from this computer or from a host, whether they are well.

mod support;

use std::{sync::Arc, time::Duration};

use jiff::{Timestamp, ToSpan};
use ops_core::checks::{Check, Checks, State, Status};
use rustls::{ServerConfig, crypto::ring, pki_types::PrivateKeyDer};
use support::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{sleep, timeout},
};
use tokio_rustls::TlsAcceptor;

fn check(url: String, from: Option<&str>) -> Check {
    Check {
        id: 0,
        name: String::new(),
        url,
        from: from.map(Into::into),
        expect: None,
        containing: String::new(),
        every: 60,
        enabled: true,
    }
}

fn open(bench: &Bench) -> Arc<Checks> {
    Arc::new(Checks::new(
        bench.directory.path(),
        bench.workspace.clone(),
        || {},
    ))
}

async fn status(checks: &Checks, id: u32) -> Status {
    checks.run_now(id).await.unwrap();
    checks
        .list()
        .unwrap()
        .into_iter()
        .find(|status| status.check.id == id)
        .unwrap()
}

/// Answers every request with `answer`, on a port of this computer.
async fn serve(answer: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream.read(&mut [0; 4096]).await;
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    port
}

#[tokio::test]
async fn asks_from_this_computer() {
    let bench = Bench::new(trusting()).await;
    let checks = open(&bench);
    let port = serve("HTTP/1.1 200 OK\r\nContent-Length: 15\r\n\r\n{\"status\":\"ok\"}").await;

    let mut wanted = check(format!("http://127.0.0.1:{port}/health"), None);
    wanted.containing = "\"ok\"".into();
    let id = checks.save(wanted.clone()).unwrap();
    let status = status(&checks, id).await;
    assert_eq!(
        (status.state, status.code),
        (State::Up, Some(200)),
        "{status:?}"
    );
    assert_eq!(status.history.len(), 1);
    assert!(status.certificate.is_none());

    wanted.id = id;
    wanted.containing = "healthy".into();
    checks.save(wanted).unwrap();
    let status = self::status(&checks, id).await;
    assert_eq!(status.state, State::Down);
    assert_eq!(status.history.len(), 1, "a new address starts afresh");

    let closed = checks
        .save(check("http://127.0.0.1:9/".into(), None))
        .unwrap();
    let status = self::status(&checks, closed).await;
    assert_eq!(status.state, State::Down);
    assert!(status.problem.unwrap().contains("Nothing answers"));
}

#[tokio::test]
async fn asks_from_a_host_what_only_it_can_reach() {
    let bench = Bench::new(trusting()).await;
    let checks = open(&bench);
    let healthy = checks
        .save(check("http://localhost:3001/health".into(), Some("web")))
        .unwrap();
    let unhealthy = checks
        .save(check("http://localhost:8080/health".into(), Some("web")))
        .unwrap();

    let status = status(&checks, healthy).await;
    assert_eq!(status.state, State::Up, "{status:?}");
    let status = self::status(&checks, unhealthy).await;
    assert_eq!(status.state, State::Down);
    assert_eq!(status.problem.as_deref(), Some("Answered 503"));
}

#[tokio::test]
async fn waits_for_the_user_instead_of_insisting() {
    let bench = Bench::new(trusting()).await;
    let checks = open(&bench);
    checks
        .save(check("http://localhost:3001/".into(), Some("web")))
        .unwrap();
    let scheduler = tokio::spawn(checks.clone().follow());
    let waiting = timeout(PATIENCE, async {
        loop {
            let status = checks.list().unwrap().remove(0);
            if status.state != State::Pending {
                return status;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(waiting.state, State::Waiting, "{waiting:?}");
    assert_eq!(bench.questions(), 0, "nobody is there to be asked");
    scheduler.abort();
}

#[tokio::test]
#[allow(deprecated)]
async fn reads_certificates_even_when_they_are_refused() {
    let bench = Bench::new(trusting()).await;
    let checks = open(&bench);
    let expires = Timestamp::now() + (12 * 24).hours();

    let mut parameters = rcgen::CertificateParams::new(vec!["localhost".into()]).unwrap();
    let not_after = expires.as_second();
    parameters.not_after = rcgen::date_time_ymd(1970, 1, 1) + Duration::from_secs(not_after as u64);
    let key = rcgen::KeyPair::generate().unwrap();
    let certificate = parameters.self_signed(&key).unwrap();
    let config = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.der().clone()],
            PrivateKeyDer::try_from(key.serialize_der()).unwrap(),
        )
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let _ = acceptor.accept(stream).await;
        }
    });

    let id = checks
        .save(check(format!("https://localhost:{port}/"), None))
        .unwrap();
    let status = status(&checks, id).await;
    assert_eq!(status.state, State::Down);
    assert!(
        status.problem.as_deref().unwrap().contains("authority"),
        "{status:?}"
    );
    let read = status.certificate.expect("the certificate is read");
    assert_eq!(read.as_second(), expires.as_second());
}
