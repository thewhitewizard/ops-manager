//! Runs a command on several hosts at once.

mod support;

use std::time::Duration;

use ops_core::{Error, broadcast::Broadcasts};
use support::*;
use tokio::time::timeout;

#[tokio::test]
async fn hosts_answer_for_themselves() {
    let bench = Bench::new(trusting()).await;
    let broadcasts = Broadcasts::default();
    let (good, bad, unknown) = tokio::join!(
        broadcasts.run(&bench.workspace, 1, "web", "echo hello"),
        broadcasts.run(&bench.workspace, 1, "web", "nonsense"),
        broadcasts.run(&bench.workspace, 1, "nowhere", "echo hello"),
    );
    let good = good.unwrap();
    assert_eq!((&*good.output, good.status), ("hello", Some(0)));
    let bad = bad.unwrap();
    assert_eq!((&*bad.output, bad.status), ("command not found", Some(127)));
    assert!(matches!(unknown, Err(Error::UnknownHost(_))));
}

#[tokio::test]
async fn stops_waiting_and_keeps_what_was_printed() {
    let bench = Bench::new(trusting()).await;
    let broadcasts = Broadcasts::default();
    let logs = "sudo -n docker logs --follow bookshop-api-1";
    let follow = broadcasts.run(&bench.workspace, 7, "web", logs);
    let stop = async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        broadcasts.stop(7);
    };
    let (answer, ()) = timeout(PATIENCE, async { tokio::join!(follow, stop) })
        .await
        .unwrap();
    let answer = answer.unwrap();
    assert_eq!(answer.status, None);
    assert!(!answer.output.is_empty() && !answer.cut);
    // The same tab may run something else.
    let next = broadcasts.run(&bench.workspace, 7, "web", "echo again");
    assert_eq!(next.await.unwrap().status, Some(0));
}
