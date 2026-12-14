//! Drives [`Workspace`] against a local SSH server.

mod support;

use std::{fs, sync::Mutex, time::Duration};

use ops_core::{
    Error, Program,
    claude::{Launch, Task},
    docker::ContainerId,
    project::{GitHub, NewProject},
    shell::{Exit, Size},
    tmux::NewWindow,
};
use ops_demo::generate_key;
use support::*;

#[tokio::test]
async fn shells_echo_resize_and_exit() {
    let bench = Bench::new(trusting()).await;
    let (id, mut events) = bench.open("web").await.unwrap();

    bench.type_in(id, "hello");
    read_until(&mut events, "hello").await;
    bench.type_in(id, "\r");

    let size = Size {
        cols: 132,
        rows: 43,
    };
    bench.workspace.resize(id, size);
    tokio::time::sleep(Duration::from_millis(100)).await;
    bench.type_in(id, "size\r");
    read_until(&mut events, "132x43\n").await;

    bench.type_in(id, "exit\r");
    assert_eq!(
        read_exit(&mut events).await,
        Exit::Finished { code: Some(0) }
    );
}

#[tokio::test]
async fn waits_for_room_when_the_host_limits_sessions() {
    let bench = Bench::new(trusting()).await;
    // Ten at most: these leave room for a single command at a time.
    let mut shells = Vec::new();
    for _ in 0..9 {
        shells.push(bench.open("web").await.unwrap());
    }
    let read = || bench.workspace.usage("web");
    let (a, b, c, d) = tokio::join!(read(), read(), read(), bench.workspace.disks("web"));
    assert!([a, b, c].into_iter().all(|usage| usage.unwrap().is_some()));
    d.unwrap();
}

#[tokio::test]
async fn no_key_is_lost_while_resizing() {
    let bench = Bench::new(trusting()).await;
    let (id, mut events) = bench.open("web").await.unwrap();
    let text: String = ('a'..='z').cycle().take(2000).collect();
    for (index, key) in (0..).zip(text.chars()) {
        let size = Size {
            cols: 80 + index % 50,
            rows: 24,
        };
        bench.workspace.resize(id, size);
        bench.type_in(id, &key.to_string());
        if index % 100 == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
    read_until(&mut events, &text).await;
}

#[tokio::test]
async fn shells_of_a_host_share_one_connection() {
    let bench = Bench::new(trusting()).await;
    let (first, second) = tokio::join!(bench.open("web"), bench.open("web"));
    let (first, _first_events) = first.unwrap();
    let (second, mut events) = second.unwrap();
    assert_eq!(bench.questions(), 1);

    bench.workspace.close_shell(first);
    bench.type_in(second, "still here");
    read_until(&mut events, "still here").await;

    bench.workspace.close_shell(second);
    assert!(matches!(
        bench.workspace.containers("web").await,
        Err(Error::NotConnected(_))
    ));
}

#[tokio::test]
async fn output_waits_for_the_terminal() {
    let bench = Bench::new(trusting()).await;
    let (id, mut events) = bench.open("web").await.unwrap();
    bench.type_in(id, "flood\r");

    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut received = 0;
    while let Ok(Event::Output(bytes)) = events.try_recv() {
        received += bytes.len();
    }
    assert!(received > 0);
    assert!(received < 3 * 1024 * 1024, "{received} bytes delivered");

    bench.workspace.rendered(id, received);
    let expected = "flood\r".len() + 8 * 1024 * 1024 + "done".len();
    while received < expected {
        let Event::Output(bytes) = next(&mut events).await else {
            panic!("shell ended");
        };
        received += bytes.len();
        bench.workspace.rendered(id, bytes.len());
    }
    assert_eq!(received, expected);
}

#[tokio::test]
async fn a_dropped_connection_can_be_reopened() {
    let bench = Bench::new(trusting()).await;
    let (id, mut events) = bench.open("web").await.unwrap();
    bench.type_in(id, "hang up\r");
    assert_eq!(read_exit(&mut events).await, Exit::Lost);

    let (id, mut events) = bench.open("web").await.unwrap();
    bench.type_in(id, "back");
    read_until(&mut events, "back").await;
}

#[tokio::test]
async fn reads_docker_through_sudo() {
    let bench = Bench::new(trusting()).await;
    let _shell = bench.open("web").await.unwrap();
    assert!(bench.workspace.ping("web").await.unwrap() < PATIENCE);
    let containers = bench.workspace.containers("web").await.unwrap();
    assert!(containers.iter().any(|c| c.project == "bookshop"));

    let usage = bench.workspace.usage("web").await.unwrap().unwrap();
    assert_eq!(usage.cores, 4);
    assert!(usage.busy < usage.elapsed && usage.memory.available < usage.memory.size);
    let disks = bench.workspace.disks("web").await.unwrap();
    let mounts: Vec<_> = disks.iter().map(|disk| disk.mount.as_str()).collect();
    assert_eq!(mounts, ["/", "/boot", "/boot/efi", "/srv/backup"]);
    let usage = bench.workspace.docker_usage("web").await.unwrap();
    assert_eq!(usage.root, "/var/lib/docker");
    assert!(usage.images.size > usage.images.unused && usage.images.unused > 0);

    let traefik = containers.iter().find(|c| c.name == "traefik").unwrap();
    let logs = Program::ContainerLogs(ContainerId::new(&traefik.id).unwrap());
    let (_, mut events) = bench.run("web", logs).await.unwrap();
    let Event::Output(bytes) = next(&mut events).await else {
        panic!("no logs");
    };
    assert!(bytes.starts_with(b"traefik | "));
}

#[tokio::test]
async fn opens_and_closes_tmux_windows() {
    let bench = Bench::new(trusting()).await;
    assert!(matches!(
        bench.workspace.windows("web").await,
        Err(Error::NotConnected(_))
    ));
    let _shell = bench.open("web").await.unwrap();
    let new = NewWindow {
        session: None,
        name: "my build".into(),
        folder: "~/app".into(),
    };
    let at = bench.workspace.create_window("web", &new).await.unwrap();
    let windows = bench.workspace.windows("web").await.unwrap().unwrap();
    let created = windows.iter().find(|window| window.at == at).unwrap();
    assert_eq!(created.session_name, "my build");
    let again = bench.workspace.create_window("web", &new).await;
    assert!(matches!(again, Err(Error::Tmux(_))));

    let (id, mut events) = bench.run("web", Program::TmuxWindow(at)).await.unwrap();
    bench.type_in(id, "hello");
    read_until(&mut events, "hello").await;

    bench.workspace.close_window("web", at).await.unwrap();
    let windows = bench.workspace.windows("web").await.unwrap().unwrap();
    assert!(windows.iter().all(|window| window.at != at));
}

#[tokio::test]
async fn starts_claude_next_to_its_other_windows() {
    let bench = Bench::new(trusting()).await;
    let _shell = bench.open("web").await.unwrap();
    let launch = Launch {
        task: Task::Server,
        folder: "~/projects/bookshop".into(),
        name: String::new(),
        remote_control: true,
    };
    let started = bench.workspace.launch_claude("web", &launch).await.unwrap();
    assert_eq!(started.name, "bookshop-2");
    let windows = bench.workspace.windows("web").await.unwrap().unwrap();
    let window = windows.iter().find(|w| w.at == started.at).unwrap();
    assert_eq!(
        (window.session_name.as_str(), window.kind.as_str()),
        ("claude", "server")
    );
    bench
        .workspace
        .restart_window("web", started.at)
        .await
        .unwrap();
}

#[tokio::test]
async fn creates_projects() {
    let bench = Bench::new(trusting()).await;
    let _shell = bench.open("web").await.unwrap();
    let mut new = NewProject {
        name: "shelf".into(),
        parent: "~/projects".into(),
        github: GitHub::Private,
    };
    let project = bench.workspace.create_project("web", &new).await.unwrap();
    assert_eq!(project.folder, "/home/deploy/projects/shelf");
    new.name = "bookshop".into();
    let taken = bench.workspace.create_project("web", &new).await;
    assert!(matches!(taken, Err(Error::Project(_))));
}

#[tokio::test]
async fn goes_through_jump_hosts() {
    let bench = Bench::new(trusting()).await;
    let (id, mut events) = bench.open("hidden").await.unwrap();
    bench.type_in(id, "inside");
    read_until(&mut events, "inside").await;
}

#[tokio::test]
async fn refuses_untrusted_and_changed_host_keys() {
    let bench = Bench::new(Scripted::default()).await;
    assert!(matches!(bench.open("web").await, Err(Error::Cancelled)));
    assert!(matches!(
        bench.open("strict").await,
        Err(Error::HostKeyRejected(_))
    ));
    assert_eq!(bench.questions(), 1, "strict hosts must not ask");

    let impostor = generate_key().public_key().to_openssh().unwrap();
    let line = format!("[127.0.0.1]:{} {impostor}\n", bench.server.port);
    fs::write(bench.path("known_hosts"), line).unwrap();
    assert!(matches!(
        bench.open("web").await,
        Err(Error::HostKeyChanged { .. })
    ));
}

#[tokio::test]
async fn retries_passwords_until_cancelled() {
    let prompter = Scripted {
        trust: true,
        secrets: Mutex::new(vec!["right", "wrong"]),
        ..Default::default()
    };
    let bench = Bench::with_password(prompter, Some("right")).await;
    bench.open("web").await.unwrap();
    // No reply left: the next question counts as cancelled.
    assert!(matches!(bench.open("strict").await, Err(Error::Cancelled)));
}

#[tokio::test]
async fn unlocks_encrypted_keys() {
    let prompter = Scripted {
        trust: true,
        secrets: Mutex::new(vec!["right", "wrong"]),
        ..Default::default()
    };
    let bench = Bench::new(prompter).await;
    let key = russh::keys::load_secret_key(bench.path("id"), None).unwrap();
    key.encrypt(&mut russh::keys::key::safe_rng(), "right")
        .unwrap()
        .write_openssh_file(bench.path("id"), Default::default())
        .unwrap();
    bench.open("web").await.unwrap();
    assert_eq!(bench.questions(), 3, "host key, wrong answer, right answer");
}

/// Guards the feature list of `russh`, where an omission goes unnoticed.
#[test]
fn speaks_to_older_servers() {
    let offered = russh::Preferred::default();
    let kex: Vec<_> = offered.kex.iter().map(AsRef::as_ref).collect();
    let ciphers: Vec<_> = offered.cipher.iter().map(AsRef::as_ref).collect();
    let keys: Vec<_> = offered.key.iter().map(ToString::to_string).collect();
    assert!(kex.contains(&"diffie-hellman-group14-sha256"), "{kex:?}");
    assert!(ciphers.contains(&"aes256-ctr"), "{ciphers:?}");
    assert!(keys.contains(&"ecdsa-sha2-nistp256".into()), "{keys:?}");
    assert!(keys.contains(&"rsa-sha2-512".into()), "{keys:?}");
}

#[tokio::test]
async fn names_the_keys_a_server_refused() {
    let bench = Bench::new(trusting()).await;
    generate_key()
        .write_openssh_file(bench.path("other"), Default::default())
        .unwrap();
    let config = fs::read_to_string(bench.path("config")).unwrap();
    let used = bench.path("id").display().to_string();
    let other = bench.path("other").display().to_string();
    fs::write(bench.path("config"), config.replace(&used, &other)).unwrap();

    let error = bench.open("web").await.unwrap_err().to_string();
    assert!(error.contains("tried: other"), "{error}");
}
