//! Runs the commands suggested by the assistant against a local SSH server.

mod support;

use std::{sync::Arc, time::Duration};

use ops_core::assistant::{Assistant, Outcome};
use support::*;
use tokio::time::timeout;

#[tokio::test]
async fn a_command_gives_its_output_and_status() {
    let bench = Bench::new(trusting()).await;
    let assistant = Assistant::default();
    for (script, output, status) in [
        ("echo hello", "hello\n", 0),
        ("nope", "command not found\n", 127),
    ] {
        let outcome = assistant.run(&bench.workspace, "web", script).await;
        let expected = Outcome {
            output: output.into(),
            status: Some(status),
        };
        assert_eq!(outcome.unwrap(), expected);
    }
}

#[tokio::test]
async fn an_endless_command_can_be_stopped() {
    let bench = Bench::new(trusting()).await;
    let assistant = Arc::new(Assistant::default());
    let run = tokio::spawn({
        let (assistant, workspace) = (assistant.clone(), bench.workspace.clone());
        async move { assistant.run(&workspace, "web", LOGS).await }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assistant.stop("web").await.unwrap();
    let outcome = timeout(PATIENCE, run).await.unwrap().unwrap().unwrap();
    assert_eq!(outcome.status, None);
    assert!(outcome.output.contains("request 00001"), "{outcome:?}");
}

/// Goes on until the channel is closed.
const LOGS: &str = "sudo -n docker logs --follow abc";
