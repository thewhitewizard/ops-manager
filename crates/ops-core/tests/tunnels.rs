//! Opens tunnels through a local SSH server.

mod support;

use std::time::Duration;

use ops_core::{
    Error,
    docker::{Action, ContainerId, ContainerName},
    tunnel::{Target, Tunnels},
};
use support::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};

fn container(name: &str, port: u16) -> Target {
    let name = ContainerName::try_from(name.to_owned()).unwrap();
    Target::Container { name, port }
}

fn address(port: u16) -> Target {
    let host = "127.0.0.1".into();
    Target::Address { host, port }
}

/// Answers every connection in the same way, from a port of this computer.
async fn serve<F>(answer: impl Fn(TcpStream) -> F + Send + 'static) -> u16
where
    F: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(answer(stream));
        }
    });
    port
}

/// What a browser gets from a local port.
async fn visit(port: u16) -> String {
    let mut stream = TcpStream::connect(("localhost", port)).await.unwrap();
    let mut page = String::new();
    let _ = stream.write_all(b"GET / HTTP/1.1\r\n\r\n").await;
    let _ = timeout(PATIENCE, stream.read_to_string(&mut page))
        .await
        .unwrap();
    page
}

#[tokio::test]
async fn tunnels_reach_containers_and_outlive_shells() {
    let bench = Bench::new(trusting()).await;
    let tunnels = Tunnels::new(bench.workspace.clone());
    let (shell, _events) = bench.open("web").await.unwrap();

    let published = tunnels.open("web", address(3001)).await.unwrap();
    let private = tunnels.open("web", container("bookshop-db-1", 5432));
    let private = private.await.unwrap();
    bench.workspace.close_shell(shell);
    assert!(visit(published.local_port).await.contains("grafana"));
    assert!(visit(private.local_port).await.contains("bookshop-db-1"));

    let again = tunnels.open("web", address(3001)).await.unwrap();
    assert_eq!(again.id, published.id);
    assert_eq!(tunnels.list().len(), 2);

    tunnels.close(published.id);
    tunnels.close_all();
    assert!(tunnels.list().is_empty());
    sleep(Duration::from_millis(100)).await;
    // Other tests may use the port of the first tunnel.
    let closed = TcpStream::connect(("127.0.0.1", private.local_port)).await;
    assert!(closed.is_err());
    assert!(matches!(
        bench.workspace.containers("web").await,
        Err(Error::NotConnected(_))
    ));
}

#[tokio::test]
async fn tunnels_carry_large_transfers() {
    const SIZE: usize = 5_000_000;
    let bench = Bench::new(trusting()).await;
    let tunnels = Tunnels::new(bench.workspace.clone());
    // Sends back everything once the other side has finished.
    let port = serve(|mut stream| async move {
        let mut received = Vec::new();
        stream.read_to_end(&mut received).await.unwrap();
        let _ = stream.write_all(&received).await;
    })
    .await;
    let tunnel = tunnels.open("web", address(port)).await.unwrap();
    // That server listens on this computer too: its port is taken.
    assert_ne!(tunnel.local_port, port);

    let sent: Vec<u8> = (0..=250).cycle().take(SIZE).collect();
    let stream = TcpStream::connect(("127.0.0.1", tunnel.local_port));
    let mut stream = stream.await.unwrap();
    stream.write_all(&sent).await.unwrap();
    stream.shutdown().await.unwrap();
    let mut received = Vec::new();
    let reading = stream.read_to_end(&mut received);
    timeout(PATIENCE, reading).await.unwrap().unwrap();
    assert!(received == sent, "{} bytes", received.len());
}

#[tokio::test]
async fn a_paused_download_does_not_freeze_shells() {
    let bench = Bench::new(trusting()).await;
    let tunnels = Tunnels::new(bench.workspace.clone());
    let (shell, mut events) = bench.open("web").await.unwrap();
    let port =
        serve(|mut stream| async move { while stream.write_all(&[0; 64 * 1024]).await.is_ok() {} })
            .await;
    let tunnel = tunnels.open("web", address(port)).await.unwrap();
    let _paused = TcpStream::connect(("127.0.0.1", tunnel.local_port))
        .await
        .unwrap();
    // Long enough to fill every buffer on the way.
    sleep(Duration::from_secs(2)).await;
    bench.type_in(shell, "still here");
    read_until(&mut events, "still here").await;
}

#[tokio::test]
async fn tunnels_come_back_after_a_cut() {
    let bench = Bench::new(trusting()).await;
    let tunnels = Tunnels::new(bench.workspace.clone());
    let (shell, mut events) = bench.open("web").await.unwrap();
    let tunnel = tunnels.open("web", address(3001)).await.unwrap();
    bench.type_in(shell, "hang up\r");
    read_exit(&mut events).await;
    assert!(visit(tunnel.local_port).await.contains("grafana"));
    assert_eq!(tunnels.list()[0].problem, None);
}

#[tokio::test]
async fn tunnels_never_ask_for_a_password_on_their_own() {
    let prompter = Scripted {
        trust: true,
        secrets: vec!["right"].into(),
        ..Default::default()
    };
    let bench = Bench::with_password(prompter, Some("right")).await;
    let tunnels = Tunnels::new(bench.workspace.clone());
    let (shell, mut events) = bench.open("web").await.unwrap();
    let tunnel = tunnels.open("web", address(3001)).await.unwrap();
    let questions = bench.questions();
    bench.type_in(shell, "hang up\r");
    read_exit(&mut events).await;

    assert_eq!(visit(tunnel.local_port).await, "");
    let problem = tunnels.list()[0].problem.clone().unwrap();
    assert!(problem.contains("open a shell"), "{problem}");
    assert_eq!(bench.questions(), questions);

    bench.prompter.secrets.lock().unwrap().push("right");
    let _shell = bench.open("web").await.unwrap();
    assert!(visit(tunnel.local_port).await.contains("grafana"));
}

#[tokio::test]
async fn says_when_nothing_answers() {
    let bench = Bench::new(trusting()).await;
    let tunnels = Tunnels::new(bench.workspace.clone());
    let refused = tunnels.open("web", address(1)).await.unwrap_err();
    assert!(refused.to_string().contains("Nothing answers"), "{refused}");
    let stopped = tunnels.open("web", container("scratch-redis", 6379)).await;
    assert!(stopped.unwrap_err().to_string().contains("not running"));
    assert!(tunnels.list().is_empty());
}

#[tokio::test]
async fn stops_and_starts_containers() {
    let bench = Bench::new(trusting()).await;
    let _shell = bench.open("web").await.unwrap();
    let state = async |name: &str| {
        let containers = bench.workspace.containers("web").await.unwrap();
        let found = containers.into_iter().find(|c| c.name == name).unwrap();
        (ContainerId::new(&found.id).unwrap(), found.state)
    };
    let (web, _) = state("bookshop-web-1").await;
    let (api, _) = state("bookshop-api-1").await;
    let both = [web, api];
    for (action, expected) in [
        (Action::Stop, "exited"),
        (Action::Start, "running"),
        (Action::Restart, "running"),
    ] {
        let workspace = &bench.workspace;
        workspace
            .control_containers("web", action, &both)
            .await
            .unwrap();
        assert_eq!(state("bookshop-web-1").await.1, expected);
        assert_eq!(state("bookshop-api-1").await.1, expected);
    }
    assert_eq!(state("traefik").await.1, "running");
}
