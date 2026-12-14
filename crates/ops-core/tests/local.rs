//! Drives a shell of this computer.

mod support;

use std::{process::Command, time::Duration};

use ops_core::shell::{Exit, Size};
use support::*;

/// Windows asks where the cursor is and waits for the answer.
const CURSOR_QUERY: &str = "\x1b[6n";
const CURSOR: &str = "\x1b[1;1R";

async fn open(bench: &Bench) -> (u32, Events) {
    let (screen, events) = recorder();
    let id = bench
        .workspace
        .open_local_shell(SIZE, screen)
        .await
        .unwrap();
    (id, events)
}

/// Reads until `found` likes what was printed, answering the terminal's queries.
async fn read_while<T>(
    bench: &Bench,
    id: u32,
    events: &mut Events,
    found: impl Fn(&str) -> Option<T>,
) -> T {
    let mut seen = String::new();
    loop {
        match next(events).await {
            Event::Output(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                if text.contains(CURSOR_QUERY) {
                    bench.type_in(id, CURSOR);
                }
                seen.push_str(&text);
            }
            Event::Exited(exit) => panic!("{exit:?} after {seen:?}"),
        }
        if let Some(value) = found(&seen) {
            return value;
        }
    }
}

/// The number printed after `label`, once it is whole.
fn number_after(seen: &str, label: &str) -> Option<u32> {
    seen.match_indices(label).find_map(|(index, _)| {
        let rest = &seen[index + label.len()..];
        let end = rest.find(|c: char| !c.is_ascii_digit())?;
        rest[..end].parse().ok()
    })
}

fn runs(process: u32) -> bool {
    let process = process.to_string();
    if cfg!(windows) {
        let filter = format!("PID eq {process}");
        let list = Command::new("tasklist")
            .args(["/FI", &filter, "/NH"])
            .output();
        String::from_utf8_lossy(&list.unwrap().stdout).contains(&process)
    } else {
        let probe = Command::new("kill").args(["-0", &process]).output();
        probe.unwrap().status.success()
    }
}

#[tokio::test]
async fn runs_commands_resizes_and_reports_the_exit_code() {
    let bench = Bench::new(trusting()).await;
    let (id, mut events) = open(&bench).await;
    let sum = if cfg!(windows) {
        "\"sum=$(40+2)\"\r"
    } else {
        "echo sum=$((40+2))\r"
    };
    bench.type_in(id, sum);
    let found = |seen: &str| number_after(seen, "sum=").filter(|&sum| sum == 42);
    read_while(&bench, id, &mut events, found).await;

    let size = Size {
        cols: 132,
        rows: 43,
    };
    bench.workspace.resize(id, size);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let width = if cfg!(windows) {
        "\"width=$([Console]::WindowWidth)\"\r"
    } else {
        "echo width=$(tput cols)\r"
    };
    bench.type_in(id, width);
    read_while(&bench, id, &mut events, |seen| {
        number_after(seen, "width=").filter(|&width| width == 132)
    })
    .await;

    bench.type_in(id, "exit 7\r");
    assert_eq!(
        read_exit(&mut events).await,
        Exit::Finished { code: Some(7) }
    );
}

#[tokio::test]
async fn closing_ends_what_runs_in_it() {
    let bench = Bench::new(trusting()).await;
    let (id, mut events) = open(&bench).await;
    let start = if cfg!(windows) {
        "$p = Start-Process ping -ArgumentList '-n 99 127.0.0.1' -NoNewWindow -PassThru; \
         \"own=$PID.child=$($p.Id).\"\r"
    } else {
        "echo own=$$. child=$$.\r"
    };
    bench.type_in(id, start);
    let (own, child) = read_while(&bench, id, &mut events, |seen| {
        Some((number_after(seen, "own=")?, number_after(seen, "child=")?))
    })
    .await;
    assert!(runs(own) && runs(child));

    bench.workspace.close_shell(id);
    let gone = async {
        while runs(own) || runs(child) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::time::timeout(PATIENCE, gone).await.unwrap();
}

#[tokio::test]
async fn closing_works_while_output_is_held_back() {
    let bench = Bench::new(trusting()).await;
    let (id, mut events) = open(&bench).await;
    let flood = if cfg!(windows) {
        "\"own=$PID.\"; while ($true) { 'flood ' * 500 }\r"
    } else {
        "echo own=$$.; yes flood\r"
    };
    bench.type_in(id, flood);
    let own = read_while(&bench, id, &mut events, |seen| number_after(seen, "own=")).await;
    // Nothing is ever reported as rendered: the shell has to wait for us.
    tokio::time::sleep(Duration::from_secs(2)).await;
    bench.workspace.close_shell(id);
    let gone = async {
        while runs(own) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::time::timeout(PATIENCE, gone).await.unwrap();
}
