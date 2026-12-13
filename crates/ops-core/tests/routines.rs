//! Runs routines against a local SSH server.

mod support;

use std::{
    fs,
    sync::{Arc, Mutex},
    time::Duration,
};

use ops_core::routines::{Observer, Outcome, Routine, Routines, Run, Schedule};
use support::*;
use tokio::time::timeout;

/// Records the failures routines report.
#[derive(Default)]
struct Journal(Mutex<Vec<String>>);

impl Observer for Journal {
    fn changed(&self) {}

    fn failed(&self, routine: &Routine, run: &Run) {
        let line = format!("{} on {}", routine.name, run.host);
        self.0.lock().unwrap().push(line);
    }
}

fn open(bench: &Bench) -> (Arc<Routines>, Arc<Journal>) {
    let journal = Arc::new(Journal::default());
    let routines = Routines::new(
        bench.directory.path(),
        bench.path("results"),
        bench.workspace.clone(),
        journal.clone(),
    );
    (Arc::new(routines), journal)
}

fn routine(script: &str) -> Routine {
    Routine {
        id: 0,
        name: "Disk".into(),
        hosts: vec!["web".into()],
        script: script.into(),
        schedule: Schedule::Every { minutes: 60 },
        enabled: true,
        keep: 2,
    }
}

/// Makes a routine look like it was saved long ago.
fn age(bench: &Bench) {
    let path = bench.path("routines.json");
    let mut list: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    list[0]["since"] = "2026-01-01T00:00:00Z".into();
    fs::write(path, list.to_string()).unwrap();
}

async fn wait_for_run(routines: &Routines, id: u32) -> Run {
    timeout(PATIENCE, async {
        loop {
            let status = &routines.list().unwrap()[0];
            if let (false, Some(run)) = (status.running, routines.runs(id).unwrap().pop()) {
                return run;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn keeps_the_latest_results() {
    let bench = Bench::new(trusting()).await;
    let (routines, journal) = open(&bench);
    let id = routines.save(routine("echo one")).unwrap();
    for script in ["echo one", "echo two", "echo three"] {
        routines
            .save(Routine {
                id,
                ..routine(script)
            })
            .unwrap();
        routines.run_now(id).await.unwrap();
    }

    let runs = routines.runs(id).unwrap();
    let outputs: Vec<_> = runs
        .iter()
        .map(|run| routines.output(run.id).unwrap())
        .collect();
    assert_eq!(outputs, ["three\n", "two\n"]);
    assert_eq!(runs[0].outcome, Outcome::Finished { code: 0 });
    let files = fs::read_dir(routines.folder(id).unwrap()).unwrap().count();
    assert_eq!(files, 2, "files of dropped runs are deleted");
    assert!(journal.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn reports_a_failure_once() {
    let bench = Bench::new(trusting()).await;
    let (routines, journal) = open(&bench);
    let id = routines.save(routine("nonsense")).unwrap();
    routines.run_now(id).await.unwrap();
    routines.run_now(id).await.unwrap();

    let runs = routines.runs(id).unwrap();
    assert_eq!(runs[0].outcome, Outcome::Finished { code: 127 });
    assert_eq!(routines.output(runs[0].id).unwrap(), "command not found\n");
    assert_eq!(*journal.0.lock().unwrap(), ["Disk on web"]);
}

#[tokio::test]
async fn catches_up_once_after_being_closed() {
    let bench = Bench::new(trusting()).await;
    // The host key has to be known for an unattended connection.
    bench.open("web").await.unwrap();
    let (routines, _) = open(&bench);
    let id = routines.save(routine("echo late")).unwrap();
    age(&bench);

    let scheduler = tokio::spawn(routines.clone().follow_schedules());
    let run = wait_for_run(&routines, id).await;
    assert_eq!(routines.output(run.id).unwrap(), "late\n");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(routines.runs(id).unwrap().len(), 1);
    scheduler.abort();
}

#[tokio::test]
async fn a_saved_routine_waits_for_its_turn() {
    let bench = Bench::new(trusting()).await;
    let (routines, _) = open(&bench);
    let id = routines.save(routine("echo early")).unwrap();
    let scheduler = tokio::spawn(routines.clone().follow_schedules());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(routines.runs(id).unwrap().is_empty());
    assert!(routines.list().unwrap()[0].next.is_some());
    scheduler.abort();
}

#[tokio::test]
async fn pauses_instead_of_insisting_when_the_user_is_needed() {
    let bench = Bench::new(trusting()).await;
    let (routines, journal) = open(&bench);
    let id = routines.save(routine("echo never")).unwrap();
    age(&bench);

    let scheduler = tokio::spawn(routines.clone().follow_schedules());
    let run = wait_for_run(&routines, id).await;
    assert!(
        matches!(&run.outcome, Outcome::Failed { message } if message.contains("needs your answer")),
        "{run:?}"
    );
    assert_eq!(bench.questions(), 0, "nobody is there to be asked");
    let status = &routines.list().unwrap()[0];
    assert!(!status.routine.enabled && status.next.is_none());
    assert_eq!(journal.0.lock().unwrap().len(), 1);
    scheduler.abort();
}
