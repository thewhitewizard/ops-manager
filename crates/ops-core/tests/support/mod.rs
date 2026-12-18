//! A [`Workspace`] connected to a local SSH server.

// Each test file uses its own part of it.
#![allow(dead_code)]

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use ops_core::{
    Error, HostKeyQuestion, HostKeyStore, Program, Prompter, SecretQuestion, Workspace,
    shell::{Exit, Screen, Size},
};
use ops_demo::{DemoHost, Login, Options, ShellMode, generate_key};
use tempfile::TempDir;
use tokio::{sync::mpsc, time::timeout};

pub const SIZE: Size = Size { cols: 80, rows: 24 };
pub const PATIENCE: Duration = Duration::from_secs(10);

pub type Events = mpsc::UnboundedReceiver<Event>;

/// Answers every question with prepared replies and records them.
#[derive(Default)]
pub struct Scripted {
    pub trust: bool,
    /// Taken from the end.
    pub secrets: Mutex<Vec<&'static str>>,
    pub asked: Mutex<Vec<String>>,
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
pub enum Event {
    Output(Vec<u8>),
    Exited(Exit),
}

pub struct Recorder(mpsc::UnboundedSender<Event>);

impl Screen for Recorder {
    fn output(&mut self, bytes: Vec<u8>) {
        let _ = self.0.send(Event::Output(bytes));
    }

    fn exited(&mut self, exit: Exit) {
        let _ = self.0.send(Event::Exited(exit));
    }
}

pub fn recorder() -> (Recorder, Events) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (Recorder(sender), receiver)
}

pub struct Bench {
    pub directory: TempDir,
    pub prompter: Arc<Scripted>,
    pub workspace: Arc<Workspace>,
    pub server: DemoHost,
}

impl Bench {
    pub async fn new(prompter: Scripted) -> Self {
        Self::with_password(prompter, None).await
    }

    pub async fn with_password(prompter: Scripted, password: Option<&str>) -> Self {
        Self::build(prompter, password, None, None, true).await
    }

    /// Its `bookshop-db-1` container leads to a Postgres server of this computer.
    pub async fn with_database(prompter: Scripted, postgres: u16) -> Self {
        Self::build(prompter, None, Some(postgres), None, true).await
    }

    /// Its `catalog-mongo-1` container leads to a MongoDB server of this computer.
    pub async fn with_mongo(prompter: Scripted, mongo: u16) -> Self {
        Self::build(prompter, None, None, Some(mongo), true).await
    }

    /// Passes no connection on, as with `AllowTcpForwarding no`.
    pub async fn without_forwarding(prompter: Scripted) -> Self {
        Self::build(prompter, None, None, None, false).await
    }

    async fn build(
        prompter: Scripted,
        password: Option<&str>,
        postgres: Option<u16>,
        mongo: Option<u16>,
        forwarding: bool,
    ) -> Self {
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
            tmux: true,
            max_sessions: 10,
            postgres,
            mongo,
            forwarding,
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
        let workspace = Arc::new(Workspace::new(
            directory.path().join("config"),
            HostKeyStore::new(Vec::new(), directory.path().join("known_hosts")),
            prompter.clone(),
        ));
        Self {
            directory,
            prompter,
            workspace,
            server,
        }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    pub fn questions(&self) -> usize {
        self.prompter.asked.lock().unwrap().len()
    }

    pub async fn open(&self, alias: &str) -> Result<(u32, Events), Error> {
        self.run(alias, Program::LoginShell).await
    }

    pub async fn run(&self, alias: &str, program: Program) -> Result<(u32, Events), Error> {
        let (screen, events) = recorder();
        let id = self
            .workspace
            .open_shell(alias, program, SIZE, screen)
            .await?;
        Ok((id, events))
    }

    pub fn type_in(&self, id: u32, text: &str) {
        self.workspace.write(id, text.as_bytes().to_vec());
    }
}

pub fn trusting() -> Scripted {
    Scripted {
        trust: true,
        ..Default::default()
    }
}

pub async fn next(events: &mut Events) -> Event {
    timeout(PATIENCE, events.recv()).await.unwrap().unwrap()
}

pub async fn read_until(events: &mut Events, expected: &str) {
    let mut seen = Vec::new();
    while !seen.ends_with(expected.as_bytes()) {
        match next(events).await {
            Event::Output(bytes) => seen.extend(bytes),
            Event::Exited(exit) => panic!("{exit:?} before {expected:?}"),
        }
    }
}

pub async fn read_exit(events: &mut Events) -> Exit {
    loop {
        if let Event::Exited(exit) = next(events).await {
            return exit;
        }
    }
}
