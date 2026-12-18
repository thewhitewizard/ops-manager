//! Deletes what Docker no longer needs: build cache and images, nothing else.
//!
//! Volumes and containers are never touched. A named image goes without `-f`,
//! so that Docker refuses one that a container started using since it was
//! listed.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Access, Engine, USAGE_TIMEOUT, ensure_success, failure, parse_size, unexpected};
use crate::{
    Error, Result,
    connection::{Connection, Output},
};

/// Containers and volumes have names and labels: only sizes leave the host.
const LIST: &str = concat!(
    "system df --verbose --format '",
    r#"{{range .Images}}{"type":"image","repository":{{json .Repository}},"tag":{{json .Tag}},"#,
    r#""containers":{{json .Containers}},"created":{{json .CreatedSince}},"#,
    r#""size":{{json .Size}},"own":{{json .UniqueSize}}}{{println}}{{end}}"#,
    r#"{{range .BuildCache}}{"type":"cache","size":{{json .Size}},"#,
    r#""inUse":{{json .InUse}},"shared":{{json .Shared}}}{{println}}{{end}}"#,
    r#"{{range .Volumes}}{"type":"volume","size":{{json .Size}}}{{println}}{{end}}'"#
);
/// Large images take minutes on a slow disk.
const DELETE_TIMEOUT: Duration = Duration::from_secs(600);
const NO_NAME: &str = "<none>";
/// What Docker allows: a name, a colon and a tag.
const MAX_REFERENCE: usize = 255 + 1 + 128;

/// The name and tag of an image, safe to place in a remote command line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct ImageReference(String);

impl ImageReference {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ImageReference {
    type Error = Error;

    fn try_from(reference: String) -> Result<Self> {
        let tagged = reference.rsplit_once(':').is_some_and(|(name, tag)| {
            // `sha256:…` is an identifier, whatever names the image has.
            name != "sha256" && !tag.is_empty() && !tag.contains('/')
        });
        let valid = tagged
            && reference.len() <= MAX_REFERENCE
            && reference.starts_with(|c: char| c.is_ascii_alphanumeric())
            && reference
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/:".contains(&b));
        if valid {
            Ok(Self(reference))
        } else {
            Err(Error::InvalidImageReference)
        }
    }
}

/// What could be deleted. Sizes are in bytes, and do not add up: images share
/// layers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Leftovers {
    pub build_cache: u64,
    pub unnamed: Unnamed,
    /// Images with a name that no container uses, even stopped.
    pub images: Vec<UnusedImage>,
    /// For information: they are never deleted.
    pub volumes: u64,
}

/// Images without a name, mostly left behind by builds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Unnamed {
    pub count: usize,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnusedImage {
    pub reference: ImageReference,
    /// In Docker's words, such as `3 weeks ago`.
    pub created: String,
    pub size: u64,
    /// The part it shares with no other image, when Docker knows.
    pub own: Option<u64>,
}

/// What the user chose to delete.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub images: Vec<ImageReference>,
    pub unnamed: bool,
    pub build_cache: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Item {
    Image { reference: ImageReference },
    Unnamed,
    BuildCache,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Fate {
    /// `freed` is Docker's own figure; it gives none for a named image.
    Deleted {
        freed: Option<u64>,
    },
    /// The image has other names: it only lost this one.
    Untagged,
    Refused {
        reason: String,
    },
    /// No answer: the deletion may still be going on.
    Unknown,
    /// Never asked for, as something went wrong before.
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cleaned {
    pub item: Item,
    pub fate: Fate,
}

impl Engine {
    pub async fn leftovers(&self, connection: &Connection) -> Result<Leftovers> {
        let access = self.access(connection).await?;
        let output = connection
            .exec_within(USAGE_TIMEOUT, &access.command(LIST))
            .await?;
        ensure_success(&output)?;
        parse_leftovers(&output.stdout)
    }

    /// Deletes one thing after the other, as a host may allow only 2 sessions
    /// at once, and says what became of each.
    pub async fn clean_up(&self, connection: &Connection, choice: &Choice) -> Result<Vec<Cleaned>> {
        let access = self.access(connection).await?;
        let mut cleaned = Vec::new();
        let mut lost = false;
        for (item, command) in commands(access, choice) {
            let fate = if lost {
                Fate::Skipped
            } else {
                let answer = connection.exec_within(DELETE_TIMEOUT, &command).await;
                fate_of(&item, answer)
            };
            lost |= matches!(fate, Fate::Unknown | Fate::Skipped);
            cleaned.push(Cleaned { item, fate });
        }
        Ok(cleaned)
    }
}

/// Images go first: the cache they share layers with can then go too.
fn commands(access: Access, choice: &Choice) -> Vec<(Item, String)> {
    let images = choice.images.iter().map(|reference| {
        let item = Item::Image {
            reference: reference.clone(),
        };
        (item, format!("rmi {}", reference.0))
    });
    let unnamed = choice
        .unnamed
        .then(|| (Item::Unnamed, "image prune -f".to_owned()));
    let cache = choice
        .build_cache
        .then(|| (Item::BuildCache, "builder prune -f".to_owned()));
    images
        .chain(unnamed)
        .chain(cache)
        .map(|(item, arguments)| (item, access.command(&arguments)))
        .collect()
}

fn fate_of(item: &Item, answer: Result<Output>) -> Fate {
    let output = match answer {
        Ok(output) => output,
        // The host had no room for one more session: nothing was started.
        Err(Error::Ssh(russh::Error::ChannelOpenFailure(_))) => return Fate::Skipped,
        // Closing a channel does not stop the program behind it.
        Err(_) => return Fate::Unknown,
    };
    match output.status {
        None => Fate::Unknown,
        Some(0) if !matches!(item, Item::Image { .. }) => Fate::Deleted {
            freed: parse_freed(&output.stdout),
        },
        Some(0) if output.stdout.lines().any(|l| l.starts_with("Deleted:")) => {
            Fate::Deleted { freed: None }
        }
        Some(0) => Fate::Untagged,
        Some(_) => {
            let reason = failure(&output).to_string();
            let reason = reason
                .strip_prefix("Error response from daemon: ")
                .unwrap_or(&reason);
            Fate::Refused {
                reason: reason.to_owned(),
            }
        }
    }
}

/// Reads `Total reclaimed space: 1.2GB`, or the `Total:  1.2GB` of buildx.
fn parse_freed(stdout: &str) -> Option<u64> {
    let mut lines = stdout.lines().rev();
    let total = lines.find(|line| line.starts_with("Total"))?;
    parse_size(total.split_once(':')?.1)
}

fn parse_leftovers(stdout: &str) -> Result<Leftovers> {
    #[derive(Deserialize)]
    #[serde(
        tag = "type",
        rename_all = "camelCase",
        rename_all_fields = "camelCase"
    )]
    enum Line {
        Image(Image),
        Cache {
            size: String,
            in_use: String,
            shared: String,
        },
        Volume {
            size: String,
        },
    }
    #[derive(Deserialize)]
    struct Image {
        repository: String,
        tag: String,
        containers: String,
        created: String,
        size: String,
        own: String,
    }

    let size_of = |text: &str| parse_size(text).unwrap_or(0);
    let mut leftovers = Leftovers::default();
    for line in stdout.lines().filter(|line| line.starts_with('{')) {
        match serde_json::from_str(line).map_err(unexpected)? {
            // Docker may not know (`N/A`): the image is then left alone.
            Line::Image(image) if image.containers != "0" => {}
            Line::Image(image) if image.repository == NO_NAME || image.tag == NO_NAME => {
                leftovers.unnamed.count += 1;
                leftovers.unnamed.size += size_of(&image.size);
            }
            Line::Image(image) => {
                let reference = format!("{}:{}", image.repository, image.tag);
                // A name that cannot be used safely is not offered.
                if let Ok(reference) = reference.try_into() {
                    leftovers.images.push(UnusedImage {
                        reference,
                        created: image.created,
                        size: size_of(&image.size),
                        own: parse_size(&image.own),
                    });
                }
            }
            // Shared entries are counted with the images.
            Line::Cache {
                size,
                in_use,
                shared,
            } => {
                if in_use != "true" && shared != "true" {
                    leftovers.build_cache += size_of(&size);
                }
            }
            Line::Volume { size } => leftovers.volumes += size_of(&size),
        }
    }
    leftovers
        .images
        .sort_by_key(|image| std::cmp::Reverse(image.size));
    Ok(leftovers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(text: &str) -> Result<ImageReference> {
        text.to_owned().try_into()
    }

    fn answer(status: Option<u32>, stdout: &str, stderr: &str) -> Result<Output> {
        Ok(Output {
            status,
            stdout: stdout.into(),
            stderr: stderr.into(),
        })
    }

    fn image() -> Item {
        Item::Image {
            reference: reference("redis:7").unwrap(),
        }
    }

    #[test]
    fn rejects_references_that_could_reach_the_shell() {
        for fine in [
            "redis:7-alpine",
            "ghcr.io/acme/bookshop-web:2.4.1",
            "localhost:5000/a__b:V1",
        ] {
            assert_eq!(reference(fine).unwrap().as_str(), fine);
        }
        for wrong in [
            "",
            "redis",
            "redis:",
            ":7",
            "-f:1",
            "--force:1",
            "redis:7; reboot",
            "redis:$(reboot)",
            "redis:`reboot`",
            "redis:7 nginx:1",
            "redis:7\nreboot",
            "<none>:<none>",
            "localhost:5000/app",
            "sha256:0123456789ab",
            "redis:7&",
            "re*:7",
        ] {
            assert!(reference(wrong).is_err(), "{wrong}");
        }
        assert!(reference(&format!("{}:1", "a".repeat(400))).is_err());
    }

    #[test]
    fn finds_what_nothing_uses() {
        let image = |repository: &str, tag: &str, containers: &str, size: &str, own: &str| {
            serde_json::json!({
                "type": "image", "repository": repository, "tag": tag, "containers": containers,
                "created": "3 weeks ago", "size": size, "own": own,
            })
            .to_string()
        };
        let cache = |in_use: &str, shared: &str| {
            format!(r#"{{"type":"cache","size":"1.5GB","inUse":"{in_use}","shared":"{shared}"}}"#)
        };
        let lines = [
            "some banner".into(),
            image("nginx", "1", "1", "1GB", "1GB"),
            image("unknown", "1", "N/A", "1GB", "N/A"),
            image("redis", "7", "0", "40MB", "N/A"),
            image("app", "1", "0", "900MB", "20MB"),
            image("$(reboot)", "1", "0", "900MB", "20MB"),
            image("<none>", "<none>", "0", "300MB", "1MB"),
            image("<none>", "<none>", "0", "200MB", "1MB"),
            image("<none>", "<none>", "2", "200MB", "1MB"),
            cache("false", "false"),
            cache("true", "false"),
            cache("false", "true"),
            r#"{"type":"volume","size":"2GB"}"#.into(),
            r#"{"type":"volume","size":"N/A"}"#.into(),
        ];
        let found = parse_leftovers(&lines.join("\n")).unwrap();
        let names: Vec<_> = found.images.iter().map(|i| i.reference.as_str()).collect();
        assert_eq!(names, ["app:1", "redis:7"], "the largest first");
        assert_eq!(found.images[0].own, Some(20_000_000));
        assert_eq!(found.images[1].own, None);
        assert_eq!((found.unnamed.count, found.unnamed.size), (2, 500_000_000));
        assert_eq!(found.build_cache, 1_500_000_000);
        assert_eq!(found.volumes, 2_000_000_000);
        assert!(parse_leftovers("{broken").is_err());
    }

    #[test]
    fn never_forces_nor_prunes_everything() {
        let choice = Choice {
            images: vec![reference("redis:7").unwrap(), reference("app:1").unwrap()],
            unnamed: true,
            build_cache: true,
        };
        let sent = |access| -> Vec<_> {
            let commands = commands(access, &choice);
            commands.into_iter().map(|(_, command)| command).collect()
        };
        assert_eq!(
            sent(Access::Direct),
            [
                "docker rmi redis:7",
                "docker rmi app:1",
                "docker image prune -f",
                "docker builder prune -f",
            ]
        );
        let through_sudo = sent(Access::Sudo);
        assert!(
            through_sudo
                .iter()
                .all(|c| c.starts_with("sudo -n docker "))
        );
        for command in sent(Access::Direct).iter().chain(&through_sudo) {
            for forbidden in [
                "system prune",
                "volume",
                "container",
                "rmi -f",
                "--force",
                "prune -a",
                "--all",
            ] {
                assert!(!command.contains(forbidden), "{command}");
            }
        }
        assert!(commands(Access::Direct, &Choice::default()).is_empty());
    }

    #[test]
    fn reads_what_docker_freed() {
        assert_eq!(
            parse_freed("Deleted Images:\ndeleted: sha256:ab\n\nTotal reclaimed space: 1.2GB\n"),
            Some(1_200_000_000)
        );
        assert_eq!(
            parse_freed("ID\tRECLAIMABLE\tSIZE\nab\ttrue\t3MB\nTotal:\t3MB\n"),
            Some(3_000_000)
        );
        assert_eq!(parse_freed(""), None);
    }

    #[test]
    fn tells_what_became_of_each() {
        let deleted = "Untagged: redis:7\nDeleted: sha256:ab\n";
        assert_eq!(
            fate_of(&image(), answer(Some(0), deleted, "")),
            Fate::Deleted { freed: None }
        );
        assert_eq!(
            fate_of(&image(), answer(Some(0), "Untagged: redis:7\n", "")),
            Fate::Untagged
        );
        let refusal = "Error response from daemon: conflict: in use\n";
        assert_eq!(
            fate_of(&image(), answer(Some(1), "", refusal)),
            Fate::Refused {
                reason: "conflict: in use".into()
            }
        );
        assert_eq!(
            fate_of(&Item::BuildCache, answer(Some(0), "Total:\t5GB\n", "")),
            Fate::Deleted {
                freed: Some(5_000_000_000)
            }
        );
        // It may have been done, or still be going on.
        assert_eq!(fate_of(&image(), answer(None, "", "")), Fate::Unknown);
        assert_eq!(fate_of(&image(), Err(Error::Timeout)), Fate::Unknown);
        let no_room = russh::ChannelOpenFailure::ResourceShortage;
        let no_room = russh::Error::ChannelOpenFailure(no_room);
        assert_eq!(fate_of(&image(), Err(no_room.into())), Fate::Skipped);
    }
}
