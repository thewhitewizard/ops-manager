//! Asks web services, from this computer or from a host, whether they are well.

mod support;

use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use jiff::{Timestamp, ToSpan};
use ops_core::{
    alerts::Alert,
    checks::{Check, Checks, Ending, Observer, State, Status},
};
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
        notify: true,
    }
}

/// Keeps what the user would be told.
#[derive(Default)]
struct Told(Mutex<Vec<Alert>>);

impl Observer for Told {
    fn changed(&self) {}

    fn alert(&self, alert: Alert) {
        self.0.lock().unwrap().push(alert);
    }
}

impl Told {
    fn take(&self) -> Vec<Alert> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

fn open(bench: &Bench) -> Arc<Checks> {
    listen(bench).0
}

fn listen(bench: &Bench) -> (Arc<Checks>, Arc<Told>) {
    let told = Arc::new(Told::default());
    let workspace = bench.workspace.clone();
    let checks = Checks::new(bench.directory.path(), workspace, told.clone());
    (Arc::new(checks), told)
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
    let (checks, told) = listen(&bench);
    let expires = Timestamp::now() + (12 * 24).hours();

    let mut parameters = rcgen::CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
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

    // Not "localhost": Windows tries IPv6 first, and waits two seconds each time.
    let id = checks
        .save(check(format!("https://127.0.0.1:{port}/"), None))
        .unwrap();
    let status = status(&checks, id).await;
    assert_eq!(status.state, State::Down);
    assert!(
        status.problem.as_deref().unwrap().contains("authority"),
        "{status:?}"
    );
    let read = status.certificate.expect("the certificate is read");
    assert_eq!(read.as_second(), expires.as_second());
    assert_eq!(status.ending, Some(Ending::Soon));
    let ending = |alerts: Vec<Alert>| {
        alerts
            .iter()
            .filter(|alert| matches!(alert, Alert::Certificate { days: 11 | 12, .. }))
            .count()
    };
    assert_eq!(ending(told.take()), 1);

    // Started again, it does not repeat itself.
    let (checks, told) = listen(&bench);
    assert_eq!(self::status(&checks, id).await.ending, Some(Ending::Soon));
    assert_eq!(ending(told.take()), 0);
}

/// Answers 200 or 503, as told.
async fn serve_until(healthy: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream.read(&mut [0; 4096]).await;
            let code = if healthy.load(Ordering::SeqCst) {
                200
            } else {
                503
            };
            let answer = format!("HTTP/1.1 {code} Any\r\nContent-Length: 0\r\n\r\n");
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    port
}

#[tokio::test]
async fn tells_when_a_service_goes_down_then_up() {
    let bench = Bench::new(trusting()).await;
    let (checks, told) = listen(&bench);
    let healthy = Arc::new(AtomicBool::new(true));
    let port = serve_until(healthy.clone()).await;
    let mut wanted = check(format!("http://127.0.0.1:{port}/"), None);
    wanted.name = "Shop".into();
    let id = checks.save(wanted.clone()).unwrap();
    wanted.id = id;

    assert_eq!(status(&checks, id).await.state, State::Up);
    healthy.store(false, Ordering::SeqCst);
    assert_eq!(status(&checks, id).await.state, State::Down);
    assert_eq!(told.take(), [], "one failure may be a hiccup");
    status(&checks, id).await;
    let down = Alert::Down {
        check: "Shop".into(),
        reason: "Answered 503".into(),
    };
    assert_eq!(told.take(), [down]);

    // Another name does not make it another failure.
    wanted.name = "Bookshop".into();
    checks.save(wanted.clone()).unwrap();
    status(&checks, id).await;
    assert_eq!(status(&checks, id).await.history.len(), 5);
    assert_eq!(told.take(), []);

    healthy.store(true, Ordering::SeqCst);
    status(&checks, id).await;
    let alerts = told.take();
    assert!(
        matches!(&alerts[..], [Alert::Up { check, .. }] if check == "Bookshop"),
        "{alerts:?}"
    );

    wanted.notify = false;
    checks.save(wanted).unwrap();
    healthy.store(false, Ordering::SeqCst);
    for _ in 0..3 {
        status(&checks, id).await;
    }
    assert_eq!(told.take(), [], "it was silenced");
}

#[tokio::test]
async fn a_paused_check_tells_nothing() {
    let bench = Bench::new(trusting()).await;
    let (checks, told) = listen(&bench);
    let port = serve("HTTP/1.1 503 Any\r\nContent-Length: 0\r\n\r\n").await;
    let id = checks
        .save(check(format!("http://127.0.0.1:{port}/"), None))
        .unwrap();
    assert!(checks.has_enabled());
    status(&checks, id).await;
    checks.enable(id, false).unwrap();
    assert!(!checks.has_enabled());
    for _ in 0..2 {
        assert_eq!(status(&checks, id).await.state, State::Paused);
    }
    checks.enable(id, true).unwrap();
    status(&checks, id).await;
    assert_eq!(told.take(), [], "it starts afresh");
    status(&checks, id).await;
    assert_eq!(told.take().len(), 1);
    checks.delete(id).unwrap();
    assert!(!checks.has_enabled());
}

#[tokio::test]
async fn the_answer_to_a_deleted_check_does_not_count() {
    let bench = Bench::new(trusting()).await;
    let (checks, told) = listen(&bench);
    // Accepts, and never answers.
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = silent.local_addr().unwrap().port();
    let id = checks
        .save(check(format!("http://127.0.0.1:{port}/"), None))
        .unwrap();
    let asking = tokio::spawn({
        let checks = checks.clone();
        async move { checks.run_now(id).await }
    });
    let (stream, _) = silent.accept().await.unwrap();
    checks.delete(id).unwrap();
    let port = serve("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await;
    let next = checks
        .save(check(format!("http://127.0.0.1:{port}/"), None))
        .unwrap();
    assert_eq!(next, id, "the number is given again");
    assert_eq!(status(&checks, next).await.state, State::Up);
    drop(stream);
    asking.await.unwrap().unwrap();
    let status = checks.list().unwrap().remove(0);
    assert_eq!((status.state, status.history.len()), (State::Up, 1));
    assert_eq!(told.take(), []);
}

#[tokio::test]
async fn a_host_that_refuses_tunnels_is_not_an_outage() {
    let bench = Bench::without_forwarding(trusting()).await;
    let (checks, told) = listen(&bench);
    let id = checks
        .save(check("http://localhost:3001/health".into(), Some("web")))
        .unwrap();
    for _ in 0..3 {
        let status = status(&checks, id).await;
        assert_eq!(status.state, State::Blocked, "{status:?}");
        assert!(status.problem.unwrap().contains("AllowTcpForwarding"));
    }
    assert_eq!(told.take(), []);
}

#[tokio::test]
async fn loads_checks_of_an_earlier_version() {
    let bench = Bench::new(trusting()).await;
    let saved = r#"[{
        "id": 4, "name": "Shop", "url": "https://shop.example.com/", "from": null,
        "expect": 200, "containing": "", "every": 300, "enabled": true
    }]"#;
    fs::write(bench.path("checks.json"), saved).unwrap();
    let status = open(&bench).list().unwrap().remove(0);
    assert_eq!((status.check.id, status.check.every), (4, 300));
    assert!(status.check.notify);
}
