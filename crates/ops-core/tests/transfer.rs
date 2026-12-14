//! Copies files between a local SSH server and this computer.

mod support;

use std::{fs, path::Path, time::Duration};

use ops_core::{
    Error,
    transfer::{Destination, State, Transfer, Transfers},
};
use support::*;

const PROJECT: &str = "/srv/bookshop";

/// Waits for a copy to be over.
async fn finish(transfers: &Transfers, id: u32) -> Transfer {
    let over = async {
        loop {
            let found = transfers.list().into_iter().find(|it| it.id == id).unwrap();
            if !matches!(found.state, State::Waiting | State::Running) {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(PATIENCE, over).await.unwrap()
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn downloads_files_without_replacing_any() {
    let bench = Bench::new(trusting()).await;
    let (shell, _events) = bench.open("web").await.unwrap();
    let transfers = Transfers::new(bench.workspace.clone());
    let folder = bench.path("downloads");
    let log = format!("{PROJECT}/logs/access.log");
    let start = async |to| transfers.download("web", &log, to).await.unwrap();

    let first = start(Destination::Folder(folder.clone())).await;
    let second = start(Destination::Folder(folder.clone())).await;
    // A copy goes on without its shell.
    bench.workspace.close_shell(shell);
    let done = finish(&transfers, first).await;
    assert_eq!((done.state, done.skipped), (State::Finished, 0));
    assert_eq!((done.name.as_str(), done.done), ("access.log", done.total));
    let twin = finish(&transfers, second).await;
    assert_eq!(
        (twin.state, &*twin.name),
        (State::Finished, "access (1).log")
    );
    assert_eq!(names(&folder), ["access (1).log", "access.log"]);
    let copy = fs::read_to_string(transfers.result(first).unwrap()).unwrap();
    assert!(copy.contains(" 00001 ") && copy.ends_with("200\n"));
    assert_eq!(copy.len() as u64, done.total);
    assert_eq!(copy.lines().count(), 40_000);

    // The connection ends with the last copy.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let late = transfers.download("web", &log, Destination::Folder(folder));
    assert!(matches!(late.await, Err(Error::NotConnected(_))));
}

#[tokio::test]
async fn downloads_where_it_is_told() {
    let bench = Bench::new(trusting()).await;
    let (_shell, _events) = bench.open("web").await.unwrap();
    let transfers = Transfers::new(bench.workspace.clone());
    let file = bench.path("mine.txt");
    fs::write(&file, "old").unwrap();
    let notes = format!("{PROJECT}/my notes/to do.txt");
    let id = transfers.download("web", &notes, Destination::File(file.clone()));
    let id = id.await.unwrap();
    assert_eq!(finish(&transfers, id).await.state, State::Finished);
    assert!(fs::read_to_string(&file).unwrap().starts_with("Réparer"));
    assert_eq!(transfers.result(id), Some(file));
}

#[tokio::test]
async fn downloads_folders_and_tells_what_is_left_out() {
    let bench = Bench::new(trusting()).await;
    let (_shell, _events) = bench.open("web").await.unwrap();
    let transfers = Transfers::new(bench.workspace.clone());
    let folder = bench.path("downloads");
    let to = Destination::Folder(folder.clone());
    let id = transfers.download("web", PROJECT, to).await.unwrap();
    let done = finish(&transfers, id).await;
    assert_eq!(done.state, State::Finished);
    // A link to a folder, and a folder nobody can read.
    assert_eq!((done.skipped, done.done), (2, done.total));
    assert_eq!(names(&folder), ["bookshop"]);
    let copy = folder.join("bookshop");
    assert!(copy.join("my notes/to do.txt").is_file());
    assert_eq!(names(&copy.join("api/books")), ["__init__.py", "models.py"]);
    assert_eq!(fs::read(copy.join("logo.png")).unwrap().len(), 20);
}

#[tokio::test]
async fn leaves_nothing_behind() {
    let bench = Bench::new(trusting()).await;
    let (_shell, _events) = bench.open("web").await.unwrap();
    let transfers = Transfers::new(bench.workspace.clone());
    let folder = bench.path("downloads");
    let start = async |name: &str| {
        let to = Destination::Folder(folder.clone());
        let path = format!("{PROJECT}/{name}");
        transfers.download("web", &path, to).await.unwrap()
    };

    for (name, reason) in [("nope", "does not exist"), ("private", "cannot read")] {
        let id = start(name).await;
        match finish(&transfers, id).await.state {
            State::Failed { message } => assert!(message.contains(reason), "{message}"),
            state => panic!("{state:?}"),
        }
        assert_eq!(transfers.result(id), None);
    }

    let (stopped, next) = (start("logs").await, start("compose.yaml").await);
    tokio::time::sleep(Duration::from_millis(15)).await;
    transfers.remove(stopped);
    // The next one takes its turn.
    assert_eq!(finish(&transfers, next).await.state, State::Finished);
    assert_eq!(names(&folder), ["compose.yaml"]);
    transfers.remove_all();
    assert!(transfers.list().is_empty());
}
