//! Lists and closes the SSH sessions of a local server.

mod support;

use ops_core::{
    Error,
    sessions::{Fate, Session, SessionRef},
};
use support::*;

async fn list(bench: &Bench) -> Vec<Session> {
    bench.workspace.sessions("web").await.unwrap().sessions
}

async fn close(bench: &Bench, at: &[SessionRef], force: bool) -> Vec<Fate> {
    let closing = bench.workspace.close_sessions("web", at, force).await;
    closing
        .unwrap()
        .iter()
        .map(|closing| closing.fate)
        .collect()
}

#[tokio::test]
async fn never_connects_to_list_sessions() {
    let bench = Bench::new(trusting()).await;
    let listing = bench.workspace.sessions("web").await;
    assert!(matches!(listing, Err(Error::NotConnected(_))));
}

#[tokio::test]
async fn closes_sessions_and_tells_which_stayed() {
    let bench = Bench::new(trusting()).await;
    let _shell = bench.open("web").await.unwrap();
    let sessions = list(&bench).await;
    assert!(sessions.is_sorted_by_key(|session| session.at.started));
    assert!(bench.workspace.sessions("web").await.unwrap().kept_forever);

    let [quiet, stubborn, other, ..] = &sessions[..] else {
        panic!("{sessions:?}");
    };
    assert!(!other.closable);
    let asked = [stubborn.at, quiet.at, other.at];
    let fates = close(&bench, &asked, false).await;
    assert_eq!(fates, [Fate::Stayed, Fate::Closed, Fate::Denied]);

    let left = list(&bench).await;
    assert_eq!(left.len(), sessions.len() - 1);
    assert!(left.contains(stubborn) && !left.contains(quiet));

    assert_eq!(close(&bench, &asked[..1], true).await, [Fate::Closed]);
    assert!(!list(&bench).await.contains(stubborn));
}

#[tokio::test]
async fn refuses_our_own_connection_and_reused_numbers() {
    let bench = Bench::new(trusting()).await;
    let _shell = bench.open("web").await.unwrap();
    let sessions = list(&bench).await;
    let own = sessions.iter().find(|session| session.own).unwrap();
    assert!(!own.closable);

    // The others are left alone too.
    let asked = [sessions[0].at, own.at];
    let refused = bench.workspace.close_sessions("web", &asked, true).await;
    assert!(matches!(refused, Err(Error::Sessions(_))));

    let reused = SessionRef {
        started: sessions[0].at.started + 1,
        ..sessions[0].at
    };
    assert_eq!(close(&bench, &[reused], true).await, [Fate::Gone]);
    assert_eq!(list(&bench).await.len(), sessions.len());
}
