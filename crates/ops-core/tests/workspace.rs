//! Drives [`Workspace`] against a local SSH server.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use ops_core::{
    Error, HostKeyQuestion, HostKeyStore, Program, Prompter, SecretQuestion, Workspace,
    docker::ContainerId,
    shell::{Exit, Screen, Size},
};
use ops_demo::{DemoHost, Login, Options, ShellMode, generate_key};
use tempfile::TempDir;
use tokio::{sync::mpsc, time::timeout};

const SIZE: Size = Size { cols: 80, rows: 24 };
const PATIENCE: Duration = Duration::from_secs(10);

type Events = mpsc::UnboundedReceiver<Event>;

/// Answers every question with prepared replies and records them.
#[derive(Default)]
struct Scripted {
    trust: bool,
    /// Taken from the end.
    secrets: Mutex<Vec<&'static str>>,
    asked: Mutex<Vec<String>>,
}

#[async_trait]
impl Prompter for Scripted {
    async fn trust_host_key(&self, question: HostKeyQuestion) -> bool {
        self.asked.lock().unwrap().push(question.fingerprint);
        self.trust
    }

    async fn secret(&self, question: SecretQuestion) -> Option<String> {
        self.asked.lock().unwrap().push(question.subject);
        self.secrets.lock().unwrap().pop().map(str::to_owned)
    }
}

#[derive(Debug)]
enum Event {
    Output(Vec<u8>),
    Exited(Exit),
}

struct Recorder(mpsc::UnboundedSender<Event>);

impl Screen for Recorder {
    fn output(&mut self, bytes: Vec<u8>) {
        let _ = self.0.send(Event::Output(bytes));
    }

    fn exited(&mut self, exit: Exit) {
        let _ = self.0.send(Event::Exited(exit));
    }
}

fn recorder() -> (Recorder, Events) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (Recorder(sender), receiver)
}

struct Bench {
    directory: TempDir,
    prompter: Arc<Scripted>,
    workspace: Workspace,
    server: DemoHost,
}

impl Bench {
    async fn new(prompter: Scripted) -> Self {
        Self::with_password(prompter, None).await
    }

    async fn with_password(prompter: Scripted, password: Option<&str>) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let key = generate_key();
        let key_path = directory.path().join("id");
        key.write_openssh_file(&key_path, Default::default())
            .unwrap();
        let options = Options {
            name: "web".into(),
            login: match password {
                Some(password) => Login::Password(password.into()),
                None => Login::Key(key.public_key().clone()),
            },
            shell: ShellMode::Scripted,
            docker_needs_sudo: true,
        };
        let server = DemoHost::start(options, 0).await.unwrap();
        let config = format!(
            "Host *\n  User test\n  HostName 127.0.0.1\n  Port {}\n  IdentitiesOnly yes\n  \
             IdentityFile \"{}\"\nHost web\nHost hidden\n  ProxyJump web\nHost strict\n  \
             StrictHostKeyChecking yes\n",
            server.port,
            key_path.display(),
        );
        fs::write(directory.path().join("config"), config).unwrap();
        let prompter = Arc::new(prompter);
        let workspace = Workspace::new(
            directory.path().join("config"),
            HostKeyStore::new(Vec::new(), directory.path().join("known_hosts")),
            prompter.clone(),
        );
        Self {
            directory,
            prompter,
            workspace,
            server,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn questions(&self) -> usize {
        self.prompter.asked.lock().unwrap().len()
    }

    async fn open(&self, alias: &str) -> Result<(u32, Events), Error> {
        self.run(alias, Program::LoginShell).await
    }

    async fn run(&self, alias: &str, program: Program) -> Result<(u32, Events), Error> {
        let (screen, events) = recorder();
        let id = self
            .workspace
            .open_shell(alias, program, SIZE, screen)
            .await?;
        Ok((id, events))
    }

    fn type_in(&self, id: u32, text: &str) {
        self.workspace.write(id, text.as_bytes().to_vec());
    }
}

fn trusting() -> Scripted {
    Scripted {
        trust: true,
        ..Default::default()
    }
}

async fn next(events: &mut Events) -> Event {
    timeout(PATIENCE, events.recv()).await.unwrap().unwrap()
}

async fn read_until(events: &mut Events, expected: &str) {
    let mut seen = Vec::new();
    while !seen.ends_with(expected.as_bytes()) {
        match next(events).await {
            Event::Output(bytes) => seen.extend(bytes),
            Event::Exited(exit) => panic!("{exit:?} before {expected:?}"),
        }
    }
}

async fn read_exit(events: &mut Events) -> Exit {
    loop {
        if let Event::Exited(exit) = next(events).await {
            return exit;
        }
    }
}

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
    let containers = bench.workspace.containers("web").await.unwrap();
    assert!(containers.iter().any(|c| c.project == "bookshop"));

    let traefik = containers.iter().find(|c| c.name == "traefik").unwrap();
    let logs = Program::ContainerLogs(ContainerId::new(&traefik.id).unwrap());
    let (_, mut events) = bench.run("web", logs).await.unwrap();
    let Event::Output(bytes) = next(&mut events).await else {
        panic!("no logs");
    };
    assert!(bytes.starts_with(b"traefik | "));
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
