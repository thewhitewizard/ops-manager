use std::path::PathBuf;

use russh::keys::{self, PublicKey, known_hosts};

use crate::Result;

/// Known server keys: OpenSSH's own files, read only, plus one file Ops
/// Manager writes to so the user's `known_hosts` is never modified.
#[derive(Debug, Clone)]
pub struct HostKeyStore {
    shared: Vec<PathBuf>,
    own: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Trusted,
    Unknown,
    /// Another key of the same type is on record in this file.
    Changed(PathBuf),
}

impl HostKeyStore {
    pub fn new(shared: Vec<PathBuf>, own: PathBuf) -> Self {
        Self { shared, own }
    }

    pub(crate) fn check(&self, host: &str, port: u16, key: &PublicKey) -> Result<Verdict> {
        let mut conflict = None;
        for file in self.shared.iter().chain([&self.own]) {
            let recorded =
                known_hosts::known_host_keys_path(host, port, file).map_err(into_error)?;
            for (_, candidate) in recorded {
                if candidate.key_data() == key.key_data() {
                    return Ok(Verdict::Trusted);
                }
                if candidate.algorithm() == key.algorithm() {
                    conflict.get_or_insert_with(|| file.clone());
                }
            }
        }
        Ok(conflict.map_or(Verdict::Unknown, Verdict::Changed))
    }

    pub(crate) fn remember(&self, host: &str, port: u16, key: &PublicKey) -> Result<()> {
        known_hosts::learn_known_hosts_path(host, port, key, &self.own).map_err(into_error)
    }
}

fn into_error(error: keys::Error) -> crate::Error {
    crate::Error::Ssh(russh::Error::Keys(error))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const SECOND: &str = "AAAAC3NzaC1lZDI1NTE5AAAAILagOJFgwaMNhBWQINinKOXmqS4Gh5NgxgriXwdOoINJ";

    #[test]
    fn remembers_keys_and_detects_changes() {
        let directory = tempfile::tempdir().unwrap();
        let shared = directory.path().join("shared");
        let own = directory.path().join("nested").join("own");
        let store = HostKeyStore::new(vec![shared.clone()], own.clone());
        let first = keys::parse_public_key_base64(FIRST).unwrap();
        let second = keys::parse_public_key_base64(SECOND).unwrap();

        assert_eq!(store.check("web", 2222, &first).unwrap(), Verdict::Unknown);
        store.remember("web", 2222, &first).unwrap();
        assert_eq!(store.check("web", 2222, &first).unwrap(), Verdict::Trusted);
        assert_eq!(
            store.check("web", 2222, &second).unwrap(),
            Verdict::Changed(own)
        );
        assert_eq!(store.check("web", 22, &second).unwrap(), Verdict::Unknown);
        assert!(!shared.exists());
    }
}
