//! Carries the core's questions to the interface and the answers back.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use async_trait::async_trait;
use ops_core::{HostKeyQuestion, Prompter, SecretQuestion};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

const EVENT: &str = "question";

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Question {
    HostKey(HostKeyQuestion),
    Secret(SecretQuestion),
}

#[derive(Clone, Serialize)]
struct Asked {
    id: u32,
    question: Question,
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum Reply {
    Trust,
    Secret(String),
    Cancel,
}

/// Questions shown to the user and not answered yet.
#[derive(Clone, Default)]
pub struct Questions(Arc<Mutex<Pending>>);

#[derive(Default)]
struct Pending {
    last_id: u32,
    waiting: HashMap<u32, oneshot::Sender<Reply>>,
}

impl Questions {
    pub fn answer(&self, id: u32, reply: Reply) {
        let waiting = self.lock().waiting.remove(&id);
        if let Some(waiting) = waiting {
            let _ = waiting.send(reply);
        }
    }

    /// Gives up on every question, when nobody can answer any more.
    pub fn cancel_all(&self) {
        // Dropping the senders counts as a cancellation.
        self.lock().waiting.clear();
    }

    fn register(&self) -> (u32, oneshot::Receiver<Reply>) {
        let (sender, receiver) = oneshot::channel();
        let mut pending = self.lock();
        pending.last_id += 1;
        let id = pending.last_id;
        pending.waiting.insert(id, sender);
        (id, receiver)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Asks through a dialog in the main window.
pub struct WindowPrompter {
    pub app: AppHandle,
    pub questions: Questions,
}

impl WindowPrompter {
    async fn ask(&self, question: Question) -> Reply {
        let (id, reply) = self.questions.register();
        if self.app.emit(EVENT, Asked { id, question }).is_err() {
            return Reply::Cancel;
        }
        reply.await.unwrap_or(Reply::Cancel)
    }
}

#[async_trait]
impl Prompter for WindowPrompter {
    async fn trust_host_key(&self, question: HostKeyQuestion) -> bool {
        matches!(self.ask(Question::HostKey(question)).await, Reply::Trust)
    }

    async fn secret(&self, question: SecretQuestion) -> Option<String> {
        match self.ask(Question::Secret(question)).await {
            Reply::Secret(value) => Some(value),
            _ => None,
        }
    }
}
