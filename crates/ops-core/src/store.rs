//! Small JSON files holding what the user saved.

use std::{
    fs,
    io::{self, ErrorKind},
    marker::PhantomData,
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

use serde::{Serialize, de::DeserializeOwned};

use crate::{Error, Result};

/// A value kept in a file, read afresh every time. A file that cannot be
/// understood is reported and never overwritten.
pub(crate) struct JsonFile<T> {
    path: PathBuf,
    lock: Mutex<()>,
    content: PhantomData<fn() -> T>,
}

impl<T: Default + Serialize + DeserializeOwned> JsonFile<T> {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::default(),
            content: PhantomData,
        }
    }

    /// The stored value, or the default one if nothing was stored yet.
    pub fn read(&self) -> Result<T> {
        let _guard = self.guard();
        self.load()
    }

    /// Changes the stored value, unless `change` fails.
    pub fn update<R>(&self, change: impl FnOnce(&mut T) -> Result<R>) -> Result<R> {
        let _guard = self.guard();
        let mut value = self.load()?;
        let result = change(&mut value)?;
        self.store(&value).map_err(|error| self.failure(error))?;
        Ok(result)
    }

    fn load(&self) -> Result<T> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(T::default()),
            Err(error) => return Err(self.failure(error)),
        };
        serde_json::from_str(&text).map_err(|error| self.failure(error))
    }

    /// Writes next to the file, then swaps: a crash leaves the old content.
    fn store(&self, value: &T) -> io::Result<()> {
        if let Some(directory) = self.path.parent() {
            fs::create_dir_all(directory)?;
        }
        let draft = self.path.with_extension("json.new");
        fs::write(&draft, serde_json::to_vec_pretty(value)?)?;
        fs::rename(&draft, &self.path)
    }

    fn failure(&self, reason: impl ToString) -> Error {
        Error::Storage {
            file: self.path.display().to_string(),
            reason: reason.to_string(),
        }
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_are_kept() {
        let directory = tempfile::tempdir().unwrap();
        let file = JsonFile::<Vec<u32>>::new(directory.path().join("new/list.json"));
        assert!(file.read().unwrap().is_empty());
        file.update(|list| {
            list.push(1);
            Ok(())
        })
        .unwrap();
        assert_eq!(file.read().unwrap(), [1]);
    }

    #[test]
    fn a_damaged_file_is_reported_and_left_alone() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("list.json");
        fs::write(&path, "[1, 2").unwrap();
        let file = JsonFile::<Vec<u32>>::new(path.clone());
        assert!(matches!(file.read(), Err(Error::Storage { .. })));
        assert!(file.update(|_| Ok(())).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "[1, 2");
    }
}
