use std::{path::Path, sync::Arc};

use russh::{
    MethodKind, MethodSet,
    client::{AuthResult, Handle, Handler, KeyboardInteractiveAuthResponse},
    keys::{
        self, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey,
        agent::{
            AgentIdentity,
            client::{AgentClient, AgentStream},
        },
    },
};
use tracing::debug;

use crate::{
    Error, Prompter, Result, SecretKind, SecretQuestion,
    ssh_config::{AuthMethod, HostSettings},
};

const SECRET_ATTEMPTS: usize = 3;

type Agent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

/// Runs the configured authentication methods until one succeeds.
///
/// The keys named in the configuration are offered before any other agent key:
/// servers count every refused key, and banning tools count them too.
pub(crate) async fn authenticate<H: Handler>(
    handle: &mut Handle<H>,
    settings: &HostSettings,
    prompter: &dyn Prompter,
) -> Result<()> {
    let remaining = match handle.authenticate_none(&settings.user).await? {
        AuthResult::Success => return Ok(()),
        AuthResult::Failure {
            remaining_methods, ..
        } => remaining_methods,
    };
    let mut attempt = Attempt {
        handle,
        settings,
        prompter,
        remaining,
        tried: Vec::new(),
    };
    for method in &settings.auth_methods {
        let done = match method {
            AuthMethod::PublicKey => attempt.public_keys().await?,
            AuthMethod::KeyboardInteractive => attempt.keyboard_interactive().await?,
            AuthMethod::Password => attempt.password().await?,
        };
        if done {
            return Ok(());
        }
    }
    let tried = if attempt.tried.is_empty() {
        "no usable key".to_owned()
    } else {
        attempt.tried.join(", ")
    };
    Err(Error::AuthenticationFailed {
        host: settings.alias.clone(),
        user: settings.user.clone(),
        tried,
    })
}

struct Attempt<'a, H: Handler> {
    handle: &'a mut Handle<H>,
    settings: &'a HostSettings,
    prompter: &'a dyn Prompter,
    remaining: MethodSet,
    tried: Vec<String>,
}

impl<H: Handler> Attempt<'_, H> {
    fn allows(&self, method: MethodKind) -> bool {
        !self.handle.is_closed() && self.remaining.contains(&method)
    }

    /// Records the server's verdict and tells whether we are in.
    fn accept(&mut self, result: AuthResult) -> bool {
        match result {
            AuthResult::Success => true,
            AuthResult::Failure {
                remaining_methods, ..
            } => {
                self.remaining = remaining_methods;
                false
            }
        }
    }

    async fn public_keys(&mut self) -> Result<bool> {
        if !self.allows(MethodKind::PublicKey) {
            return Ok(false);
        }
        let rsa_hash = self.handle.best_supported_rsa_hash().await?.flatten();
        let mut agent = connect_agent().await;
        let mut agent_keys = match &mut agent {
            Some(agent) => agent_identities(agent).await,
            None => Vec::new(),
        };
        let use_whole_agent = !self.settings.identities_only;

        if use_whole_agent
            && !self.settings.explicit_identities
            && let Some(agent) = &mut agent
        {
            for key in agent_keys.drain(..) {
                if self.agent_key(agent, key, rsa_hash).await? {
                    return Ok(true);
                }
            }
        }

        let settings = self.settings;
        for path in &settings.identity_files {
            if !self.allows(MethodKind::PublicKey) {
                return Ok(false);
            }
            let held = public_half(path).and_then(|public| {
                agent_keys
                    .iter()
                    .position(|key| key.key_data() == public.key_data())
            });
            let accepted = match (held, &mut agent) {
                (Some(index), Some(agent)) => {
                    let key = agent_keys.remove(index);
                    self.agent_key(agent, key, rsa_hash).await?
                }
                _ => self.key_file(path, rsa_hash).await?,
            };
            if accepted {
                return Ok(true);
            }
        }

        if use_whole_agent && let Some(agent) = &mut agent {
            for key in agent_keys {
                if self.agent_key(agent, key, rsa_hash).await? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    async fn agent_key(
        &mut self,
        agent: &mut Agent,
        key: PublicKey,
        rsa_hash: Option<HashAlg>,
    ) -> Result<bool> {
        if !self.allows(MethodKind::PublicKey) {
            return Ok(false);
        }
        let hash = rsa_hash.filter(|_| key.algorithm().is_rsa());
        self.tried.push(format!("agent key {}", key.comment()));
        let result = self
            .handle
            .authenticate_publickey_with(&self.settings.user, key, hash, agent)
            .await;
        match result {
            Ok(result) => Ok(self.accept(result)),
            Err(error) => {
                debug!(%error, "the agent could not sign");
                Ok(false)
            }
        }
    }

    async fn key_file(&mut self, path: &Path, rsa_hash: Option<HashAlg>) -> Result<bool> {
        let Some(key) = self.load_key(path).await? else {
            return Ok(false);
        };
        self.tried.push(file_name(path));
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), rsa_hash);
        let result = self
            .handle
            .authenticate_publickey(&self.settings.user, key)
            .await?;
        Ok(self.accept(result))
    }

    async fn load_key(&mut self, path: &Path) -> Result<Option<PrivateKey>> {
        match keys::load_secret_key(path, None) {
            Ok(key) => return Ok(Some(key)),
            Err(keys::Error::KeyIsEncrypted) => {}
            // Default identities are guesses: their absence is not news.
            Err(keys::Error::IO(_)) if !self.settings.explicit_identities => return Ok(None),
            Err(error) => {
                self.tried.push(format!("{} ({error})", file_name(path)));
                return Ok(None);
            }
        }
        let question = SecretQuestion {
            subject: path.display().to_string(),
            ..self.question(SecretKind::Passphrase)
        };
        for attempt in 0..SECRET_ATTEMPTS {
            let passphrase = self.ask(&question, attempt).await?;
            if let Ok(key) = keys::load_secret_key(path, Some(&passphrase)) {
                return Ok(Some(key));
            }
        }
        self.tried
            .push(format!("{} (wrong passphrase)", file_name(path)));
        Ok(None)
    }

    async fn keyboard_interactive(&mut self) -> Result<bool> {
        if !self.allows(MethodKind::KeyboardInteractive) {
            return Ok(false);
        }
        self.tried.push("keyboard-interactive".into());
        for attempt in 0..SECRET_ATTEMPTS {
            let mut response = self
                .handle
                .authenticate_keyboard_interactive_start(&self.settings.user, None)
                .await?;
            loop {
                match response {
                    KeyboardInteractiveAuthResponse::Success => return Ok(true),
                    KeyboardInteractiveAuthResponse::Failure {
                        remaining_methods, ..
                    } => {
                        self.remaining = remaining_methods;
                        break;
                    }
                    KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                        let mut answers = Vec::with_capacity(prompts.len());
                        for prompt in prompts {
                            let question = SecretQuestion {
                                subject: prompt.prompt.trim().to_owned(),
                                echo: prompt.echo,
                                ..self.question(SecretKind::Challenge)
                            };
                            answers.push(self.ask(&question, attempt).await?);
                        }
                        response = self
                            .handle
                            .authenticate_keyboard_interactive_respond(answers)
                            .await?;
                    }
                }
            }
            if !self.allows(MethodKind::KeyboardInteractive) {
                break;
            }
        }
        Ok(false)
    }

    async fn password(&mut self) -> Result<bool> {
        if !self.allows(MethodKind::Password) {
            return Ok(false);
        }
        self.tried.push("password".into());
        let user = &self.settings.user;
        let question = SecretQuestion {
            subject: user.clone(),
            ..self.question(SecretKind::Password)
        };
        for attempt in 0..SECRET_ATTEMPTS {
            let password = self.ask(&question, attempt).await?;
            let result = self.handle.authenticate_password(user, password).await?;
            if self.accept(result) {
                return Ok(true);
            }
            if !self.allows(MethodKind::Password) {
                break;
            }
        }
        Ok(false)
    }

    fn question(&self, kind: SecretKind) -> SecretQuestion {
        SecretQuestion {
            host: self.settings.alias.clone(),
            kind,
            subject: String::new(),
            echo: false,
            retry: false,
        }
    }

    async fn ask(&self, question: &SecretQuestion, attempt: usize) -> Result<String> {
        let question = SecretQuestion {
            retry: attempt > 0,
            ..question.clone()
        };
        self.prompter.secret(question).await.ok_or(Error::Cancelled)
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
}

/// The public key stored next to a private key, or `path` itself when the
/// configuration points at a `.pub` file.
fn public_half(path: &Path) -> Option<PublicKey> {
    let mut sibling = path.as_os_str().to_owned();
    sibling.push(".pub");
    keys::load_public_key(sibling)
        .or_else(|_| keys::load_public_key(path))
        .ok()
}

async fn agent_identities(agent: &mut Agent) -> Vec<PublicKey> {
    let identities = agent.request_identities().await.unwrap_or_else(|error| {
        debug!(%error, "the agent did not list its keys");
        Vec::new()
    });
    identities
        .into_iter()
        .filter_map(|identity| match identity {
            AgentIdentity::PublicKey { mut key, comment } => {
                key.set_comment(comment);
                Some(key)
            }
            AgentIdentity::Certificate { .. } => None,
        })
        .collect()
}

#[cfg(windows)]
async fn connect_agent() -> Option<Agent> {
    const OPENSSH_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";
    let pipe = std::env::var("SSH_AUTH_SOCK")
        .ok()
        .filter(|path| path.starts_with(r"\\"))
        .unwrap_or_else(|| OPENSSH_PIPE.to_owned());
    AgentClient::connect_named_pipe(pipe)
        .await
        .ok()
        .map(AgentClient::dynamic)
}

#[cfg(unix)]
async fn connect_agent() -> Option<Agent> {
    AgentClient::connect_env()
        .await
        .ok()
        .map(AgentClient::dynamic)
}
