//! Commands the user saved to run again.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Error, Result, script, store::JsonFile};

pub type CommandId = u32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCommand {
    /// Zero for a command that is not saved yet.
    pub id: CommandId,
    pub name: String,
    /// One or more shell lines, with `{variables}`.
    pub script: String,
}

/// The list of saved commands, in `commands.json`.
pub struct Commands {
    file: JsonFile<Vec<SavedCommand>>,
}

impl Commands {
    pub fn new(data: &Path) -> Self {
        Self {
            file: JsonFile::new(data.join("commands.json")),
        }
    }

    pub fn list(&self) -> Result<Vec<SavedCommand>> {
        let mut commands = self.file.read()?;
        commands.sort_by_key(|command| command.name.to_lowercase());
        Ok(commands)
    }

    /// Adds a command, or replaces the one with the same identifier.
    pub fn save(&self, mut command: SavedCommand) -> Result<CommandId> {
        command.name = required(&command.name, "a name")?;
        command.script = required(&command.script, "a command")?;
        self.file.update(|commands| {
            match commands.iter_mut().find(|known| known.id == command.id) {
                Some(known) => *known = command.clone(),
                None => {
                    command.id = 1 + commands.iter().map(|known| known.id).max().unwrap_or(0);
                    commands.push(command.clone());
                }
            }
            Ok(command.id)
        })
    }

    pub fn delete(&self, id: CommandId) -> Result<()> {
        self.file.update(|commands| {
            commands.retain(|command| command.id != id);
            Ok(())
        })
    }
}

impl SavedCommand {
    pub fn variables(&self) -> Vec<String> {
        script::variables(&self.script)
    }
}

/// Trims what the user typed and refuses to leave it empty.
pub(crate) fn required(text: &str, what: &'static str) -> Result<String> {
    let text = text.replace("\r\n", "\n").trim().to_owned();
    if text.is_empty() {
        return Err(Error::Missing(what));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(id: CommandId, name: &str) -> SavedCommand {
        SavedCommand {
            id,
            name: name.into(),
            script: " uptime\r\n".into(),
        }
    }

    #[test]
    fn saves_renames_and_deletes() {
        let directory = tempfile::tempdir().unwrap();
        let commands = Commands::new(directory.path());
        let uptime = commands.save(command(0, "Uptime")).unwrap();
        commands.save(command(0, "disk")).unwrap();
        commands.save(command(uptime, " Load ")).unwrap();

        let list = commands.list().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(
            (list[0].name.as_str(), list[1].name.as_str()),
            ("disk", "Load")
        );
        assert_eq!(list[1].script, "uptime");

        commands.delete(uptime).unwrap();
        assert_eq!(commands.list().unwrap().len(), 1);
        assert!(commands.save(command(0, "  ")).is_err());
    }
}
