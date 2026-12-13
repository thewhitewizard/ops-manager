use async_trait::async_trait;
use serde::Serialize;

/// An unknown server presenting its key for the first time.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostKeyQuestion {
    pub host: String,
    pub algorithm: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretKind {
    /// Passphrase protecting a private key file.
    Passphrase,
    Password,
    /// Free-form question asked by the server, such as a one-time code.
    Challenge,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretQuestion {
    pub host: String,
    pub kind: SecretKind,
    /// Key path, user name or server question, depending on `kind`.
    pub subject: String,
    /// Whether the answer may be shown while typing.
    pub echo: bool,
    /// Whether the previous answer to this question was wrong.
    pub retry: bool,
}

/// How the core asks the user something while a connection is being set up.
#[async_trait]
pub trait Prompter: Send + Sync {
    async fn trust_host_key(&self, question: HostKeyQuestion) -> bool;

    /// Returns `None` when the user cancels.
    async fn secret(&self, question: SecretQuestion) -> Option<String>;
}

/// Nobody is there to answer: every question is declined.
pub(crate) struct Absent;

#[async_trait]
impl Prompter for Absent {
    async fn trust_host_key(&self, _: HostKeyQuestion) -> bool {
        false
    }

    async fn secret(&self, _: SecretQuestion) -> Option<String> {
        None
    }
}
