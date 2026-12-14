//! Browses the files of a local SSH server, and follows its shells.

mod support;

use ops_core::{
    Error, Program,
    docker::ContainerId,
    files::{Kind, Part},
    tmux::WindowRef,
};
use support::*;

const PROJECT: &str = "/tmp/bookshop";

#[tokio::test]
async fn lists_folders_first_and_follows_links() {
    let bench = Bench::new(trusting()).await;
    let (_id, _events) = bench.open("web").await.unwrap();

    let home = bench.workspace.folder("web", "").await.unwrap();
    assert_eq!((home.path.as_str(), home.left_out), (PROJECT, 0));
    let names: Vec<_> = home.entries.iter().map(|entry| &*entry.name).collect();
    assert_eq!(
        names,
        [
            "api",
            "current",
            "logs",
            "my notes",
            "private",
            ".env.example",
            "compose.yaml",
            "logo.png",
            "README.md"
        ]
    );
    let current = &home.entries[1];
    assert_eq!((current.kind, current.link), (Kind::Folder, true));

    let linked = format!("{PROJECT}/current/books/..");
    let api = bench.workspace.folder("web", &linked).await.unwrap();
    assert_eq!(api.path, format!("{PROJECT}/api"));
}

#[tokio::test]
async fn reads_text_whole_or_in_part() {
    let bench = Bench::new(trusting()).await;
    let (_id, _events) = bench.open("web").await.unwrap();
    let read = async |name: &str, part| {
        let path = format!("{PROJECT}/{name}");
        bench.workspace.read_file("web", &path, part).await
    };

    let notes = read("my notes/to do.txt", Part::Start).await.unwrap();
    assert!(notes.text.unwrap().starts_with("Réparer"));
    assert!(!notes.partial && notes.modified.is_some());

    let start = read("logs/access.log", Part::Start).await.unwrap();
    let end = read("logs/access.log", Part::End).await.unwrap();
    assert!(start.partial && end.partial);
    let (start, end) = (start.text.unwrap(), end.text.unwrap());
    assert!(start.len() > 1_000_000 && start.contains(" 00001 ") && start.ends_with("200\n"));
    assert!(end.len() > 1_000_000 && end.starts_with("2026-") && end.contains(" 40000 "));

    assert_eq!(read("logo.png", Part::Start).await.unwrap().text, None);
    let empty = read("api/books/__init__.py", Part::End).await.unwrap();
    assert_eq!(empty.text.as_deref(), Some(""));
}

#[tokio::test]
async fn explains_what_cannot_be_read() {
    let bench = Bench::new(trusting()).await;
    let (id, _events) = bench.open("web").await.unwrap();
    let error = async |name: &str| {
        let path = format!("{PROJECT}/{name}");
        let result = bench.workspace.read_file("web", &path, Part::Start).await;
        result.unwrap_err().to_string()
    };
    assert!(error("nope").await.ends_with("does not exist"));
    assert!(
        error("private/key.txt")
            .await
            .contains("account cannot read")
    );
    assert!(error("api").await.ends_with("is not a file"));
    // The session goes on after a failure.
    assert!(bench.workspace.folder("web", PROJECT).await.is_ok());

    // Browsing does not keep the connection open.
    bench.workspace.close_shell(id);
    assert!(matches!(
        bench.workspace.folder("web", "").await,
        Err(Error::NotConnected(_))
    ));
}

#[tokio::test]
async fn follows_each_shell() {
    let bench = Bench::new(trusting()).await;
    let (first, mut first_events) = bench.open("web").await.unwrap();
    let logs = Program::ContainerLogs(ContainerId::new("3f2a91c07be4").unwrap());
    let (logs, _logs_events) = bench.run("web", logs).await.unwrap();
    let (second, mut second_events) = bench.open("web").await.unwrap();
    let place = async |id| bench.workspace.whereabouts(id).await.unwrap();

    bench.type_in(first, "cd /srv/my app\r");
    read_until(&mut first_events, "app\r").await;
    bench.type_in(second, "cd /opt\r");
    read_until(&mut second_events, "/opt\r").await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    assert_eq!(place(second).await.as_deref(), Some("/opt"));
    assert_eq!(place(first).await.as_deref(), Some("/srv/my app"));
    assert_eq!(place(logs).await, None);

    // Shells found once are not mistaken for others later.
    bench.workspace.close_shell(first);
    assert_eq!(place(second).await.as_deref(), Some("/opt"));
    assert_eq!(place(first).await, None);

    let window = WindowRef {
        session: 0,
        window: 0,
    };
    let (window, _window_events) = bench.run("web", Program::TmuxWindow(window)).await.unwrap();
    assert_eq!(place(window).await.as_deref(), Some("/tmp/bookshop/api"));
}
