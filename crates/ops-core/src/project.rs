//! New projects on a host: a folder under git, and on GitHub if wanted.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    connection::Connection,
    script::{in_user_shell, quote_folder, quote_word},
};

const SCRIPT: &str = include_str!("new_project.sh");
const MARK: &str = "ops-manager:";
/// Creating a GitHub repository and pushing to it takes a few seconds.
const TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GitHub {
    None,
    Private,
    Public,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProject {
    /// Name of the folder and of the repository.
    pub name: String,
    /// The folder to create it in.
    pub parent: String,
    pub github: GitHub,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Project {
    pub folder: String,
    /// What went wrong once the project was usable.
    pub warning: Option<String>,
}

pub(crate) async fn create(connection: &Connection, new: &NewProject) -> Result<Project> {
    let output = connection.exec_within(TIMEOUT, &command(new)?).await?;
    parse(&output.stdout)
}

fn command(new: &NewProject) -> Result<String> {
    let (name, parent) = (new.name.trim(), new.parent.trim());
    if !is_valid(name) {
        return Err(Error::Project(
            "Use letters, digits, “-”, “_” or “.” for the name, starting with a letter or a digit"
                .to_owned(),
        ));
    }
    if parent.is_empty() {
        return Err(Error::Missing("a folder"));
    }
    let visibility = match new.github {
        GitHub::None => "none",
        GitHub::Private => "private",
        GitHub::Public => "public",
    };
    // Through the user's shell, which knows where `gh` is.
    Ok(in_user_shell(&format!(
        "exec sh -c {} sh {name} {} {visibility}",
        quote_word(SCRIPT),
        quote_folder(parent),
    )))
}

/// What both GitHub and every shell accept as it is.
fn is_valid(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn parse(stdout: &str) -> Result<Project> {
    let find = |what: &str| {
        stdout.lines().find_map(|line| {
            let text = line.strip_prefix(MARK)?.strip_prefix(what)?;
            Some(text.strip_prefix(':')?.trim().to_owned())
        })
    };
    if let Some(reason) = find("error") {
        return Err(Error::Project(reason));
    }
    Ok(Project {
        folder: find("folder")
            .ok_or_else(|| Error::Project("The host did not create the project".to_owned()))?,
        warning: find("warning"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_answer_of_the_host() {
        let project = parse("motd\nops-manager:folder:/srv/a:b\n").unwrap();
        assert_eq!(project.folder, "/srv/a:b");
        assert_eq!(project.warning, None);
        let warned = parse("ops-manager:folder:/a\nops-manager:warning:no network\n").unwrap();
        assert_eq!(warned.warning.as_deref(), Some("no network"));
        let error = parse("ops-manager:error:no git\n").unwrap_err();
        assert_eq!(error.to_string(), "no git");
        assert!(parse("").is_err());
    }

    #[test]
    fn only_accepts_names_that_are_safe_everywhere() {
        assert!(is_valid("my-app_2.0"));
        for name in ["", "-x", ".x", "a b", "a/b", "a;b", "é"] {
            assert!(!is_valid(name), "{name}");
        }
    }
}
