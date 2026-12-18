//! Just enough of the Docker command line to answer Ops Manager.

use std::collections::{HashMap, HashSet};

use serde_json::json;

pub enum Reply {
    Text { text: String, status: u32 },
    Error { text: &'static str, status: u32 },
    Logs(String),
    Shell,
}

struct Fixture {
    project: &'static str,
    name: &'static str,
    image: &'static str,
    state: &'static str,
    status: &'static str,
    ports: &'static str,
}

const CONTAINERS: &[Fixture] = &[
    Fixture {
        project: "traefik",
        name: "traefik",
        image: "traefik:v3.5",
        state: "running",
        status: "Up 3 weeks",
        ports: "0.0.0.0:80->80/tcp, [::]:80->80/tcp, 0.0.0.0:443->443/tcp, [::]:443->443/tcp",
    },
    Fixture {
        project: "bookshop",
        name: "bookshop-web-1",
        image: "ghcr.io/acme/bookshop-web:2.4.1",
        state: "running",
        status: "Up 2 days (healthy)",
        ports: "3000/tcp",
    },
    Fixture {
        project: "bookshop",
        name: "bookshop-api-1",
        image: "ghcr.io/acme/bookshop-api:2.4.1",
        state: "running",
        status: "Up 5 minutes (unhealthy)",
        ports: "127.0.0.1:8080->8080/tcp",
    },
    Fixture {
        project: "bookshop",
        name: "bookshop-db-1",
        image: "postgres:17-alpine",
        state: "running",
        status: "Up 2 days (healthy)",
        ports: "5432/tcp",
    },
    Fixture {
        project: "bookshop",
        name: "bookshop-migrate-1",
        image: "ghcr.io/acme/bookshop-api:2.4.1",
        state: "exited",
        status: "Exited (0) 2 days ago",
        ports: "",
    },
    Fixture {
        project: "monitoring",
        name: "grafana",
        image: "grafana/grafana:12.1.0",
        state: "running",
        status: "Up 3 weeks",
        ports: "127.0.0.1:3001->3000/tcp",
    },
    Fixture {
        project: "monitoring",
        name: "node-exporter",
        image: "prom/node-exporter:v1.9.1",
        state: "restarting",
        status: "Restarting (1) 12 seconds ago",
        ports: "",
    },
    Fixture {
        project: "",
        name: "scratch-redis",
        image: "redis:8-alpine",
        state: "exited",
        status: "Exited (137) 4 days ago",
        ports: "",
    },
    Fixture {
        project: "bookshop",
        name: "bookshop-queue-1",
        image: "rabbitmq:4-management",
        state: "running",
        status: "Up 2 days",
        ports: "4369/tcp, 5671-5672/tcp, 15671-15672/tcp",
    },
    Fixture {
        project: "catalog",
        name: "catalog-mongo-1",
        image: "mongo:8.0",
        state: "running",
        status: "Up 4 days",
        ports: "27017/tcp",
    },
];

const MB: u64 = 1_000_000;

/// An image no container of the list uses.
struct Leftover {
    /// Empty for what builds leave behind.
    name: &'static str,
    tag: &'static str,
    created: &'static str,
    size: u64,
    /// The part shared with no other image.
    own: u64,
}

const LEFTOVERS: &[Leftover] = &[
    Leftover {
        name: "ghcr.io/acme/bookshop-web",
        tag: "2.4.0",
        created: "2 weeks ago",
        size: 1240 * MB,
        own: 310 * MB,
    },
    Leftover {
        name: "ghcr.io/acme/bookshop-api",
        tag: "2.3.2",
        created: "5 weeks ago",
        size: 980 * MB,
        own: 270 * MB,
    },
    Leftover {
        name: "postgres",
        tag: "16-alpine",
        created: "4 months ago",
        size: 276 * MB,
        own: 268 * MB,
    },
    Leftover {
        name: "amacneil/dbmate",
        tag: "2.28",
        created: "3 months ago",
        size: 41 * MB,
        own: 33 * MB,
    },
    Leftover {
        name: "",
        tag: "",
        created: "3 days ago",
        size: 1250 * MB,
        own: 420 * MB,
    },
    Leftover {
        name: "",
        tag: "",
        created: "6 days ago",
        size: 1230 * MB,
        own: 390 * MB,
    },
];
/// The image a container started using since it was listed.
const TAKEN: &str = "ghcr.io/acme/bookshop-web:2.4.0";

/// What the images in use take, and the layers the others share.
const USED_IMAGES: u64 = 9100 * MB;
const SHARED_LAYERS: u64 = 2400 * MB;
const BUILD_CACHE: u64 = 5300 * MB;
const VOLUMES: u64 = 9400 * MB;

impl Leftover {
    fn reference(&self) -> String {
        format!("{}:{}", self.name, self.tag)
    }
}

/// Address of the first container; the others follow.
const FIRST_ADDRESS: u8 = 2;

/// A fake engine, which remembers the containers started and stopped, and the
/// images deleted.
#[derive(Default)]
pub struct Docker {
    /// Whether a container runs, for those that changed since the beginning.
    changed: HashMap<usize, bool>,
    /// The leftovers deleted since.
    deleted: HashSet<usize>,
    cache_deleted: bool,
}

impl Docker {
    /// Answers a command line, or returns `None` when it is not about Docker.
    pub fn answer(&mut self, command: &str, needs_sudo: bool) -> Option<Reply> {
        let (sudo, command) = match command.strip_prefix("sudo -n ") {
            Some(rest) => (true, rest),
            None => (false, command),
        };
        let arguments = command.strip_prefix("docker ")?;
        if needs_sudo && !sudo {
            return Some(Reply::Error {
                text: "permission denied while trying to connect to the Docker daemon socket\n",
                status: 1,
            });
        }
        Some(match arguments.split(' ').next()? {
            "version" => Reply::Text {
                text: "28.5.1\n".into(),
                status: 0,
            },
            "ps" => Reply::Text {
                text: if arguments.contains("json") {
                    self.list()
                } else {
                    self.table()
                },
                status: 0,
            },
            "info" => Reply::Text {
                text: "/var/lib/docker\n".into(),
                status: 0,
            },
            "system" if arguments.starts_with("system df --verbose --format ") => Reply::Text {
                text: self.leftovers(),
                status: 0,
            },
            "system" if arguments.starts_with("system df --format ") => Reply::Text {
                text: self.usage(),
                status: 0,
            },
            "rmi" => self.delete_image(arguments),
            "image" if arguments == "image prune -f" => {
                let freed = self.delete(|leftover| leftover.name.is_empty());
                Reply::Text {
                    text: format!("Total reclaimed space: {}\n", megabytes(freed)),
                    status: 0,
                }
            }
            "builder" if arguments == "builder prune -f" => {
                let freed = megabytes(self.build_cache());
                self.cache_deleted = true;
                Reply::Text {
                    text: format!("ID\tRECLAIMABLE\tSIZE\tLAST ACCESSED\nTotal:\t{freed}\n"),
                    status: 0,
                }
            }
            "logs" if arguments.contains(" --follow ") || arguments.contains(" -f ") => {
                Reply::Logs(name_of(arguments))
            }
            "logs" => Reply::Text {
                text: recent_logs(&name_of(arguments)),
                status: 0,
            },
            "exec" => Reply::Shell,
            verb @ ("start" | "stop" | "restart") => {
                for index in named(arguments) {
                    self.changed.insert(index, verb != "stop");
                }
                Reply::Text {
                    text: String::new(),
                    status: 0,
                }
            }
            "container" if arguments.contains(".Config.Env") => Reply::Text {
                text: named(arguments)
                    .filter(|index| self.state(*index).0 == "running")
                    .map(|index| {
                        let name = CONTAINERS[index].name;
                        if is_database(name) {
                            format!("/{name} \"POSTGRES_USER=bookshop\" \"POSTGRES_DB=bookshop\"\n")
                        } else if is_mongo(name) {
                            format!(
                                "/{name} \"MONGO_INITDB_ROOT_USERNAME=catalog\" \
                                 \"MONGO_INITDB_DATABASE=catalog\"\n"
                            )
                        } else {
                            format!("/{name}\n")
                        }
                    })
                    .collect(),
                status: 0,
            },
            "container" => {
                let running = named(arguments).find(|index| self.state(*index).0 == "running");
                Reply::Text {
                    text: running.map_or("\n".into(), |index| format!("{} \n", address(index))),
                    status: 0,
                }
            }
            _ => Reply::Error {
                text: "unknown docker command\n",
                status: 1,
            },
        })
    }

    /// What was freed on the disk since the beginning.
    pub fn freed(&self) -> u64 {
        let images = self.deleted.iter().map(|index| LEFTOVERS[*index].own);
        images.sum::<u64>() + BUILD_CACHE - self.build_cache()
    }

    fn build_cache(&self) -> u64 {
        if self.cache_deleted { 0 } else { BUILD_CACHE }
    }

    /// The images nothing uses that are still there.
    fn left(&self) -> impl Iterator<Item = (usize, &'static Leftover)> {
        LEFTOVERS
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.deleted.contains(index))
    }

    /// Deletes leftovers and returns the space they took.
    fn delete(&mut self, chosen: impl Fn(&Leftover) -> bool) -> u64 {
        let found: Vec<_> = self.left().filter(|(_, left)| chosen(left)).collect();
        self.deleted.extend(found.iter().map(|(index, _)| *index));
        found.iter().map(|(_, leftover)| leftover.own).sum()
    }

    fn delete_image(&mut self, arguments: &str) -> Reply {
        let reference = arguments.strip_prefix("rmi ").unwrap_or_default();
        if reference == TAKEN {
            return Reply::Error {
                text: "Error response from daemon: conflict: unable to remove repository \
                       reference \"ghcr.io/acme/bookshop-web:2.4.0\" (must force) - container \
                       5b0c8e1fd2a7 is using its referenced image 3f9a1c27be40\n",
                status: 1,
            };
        }
        if self.delete(|leftover| leftover.reference() == reference) == 0 {
            return Reply::Error {
                text: "Error response from daemon: No such image\n",
                status: 1,
            };
        }
        Reply::Text {
            text: format!("Untagged: {reference}\nDeleted: sha256:{}\n", id(0)),
            status: 0,
        }
    }

    fn usage(&self) -> String {
        let unused = SHARED_LAYERS + self.left().map(|(_, left)| left.own).sum::<u64>();
        let cache = self.build_cache();
        let lines = [
            ("Images", USED_IMAGES + unused, unused),
            ("Containers", 460 * MB, 41 * MB),
            ("Local Volumes", VOLUMES, 310 * MB),
            ("Build Cache", cache, cache),
        ];
        let lines = lines.iter().map(|(kind, size, unused)| {
            let line = json!({
                "Type": kind,
                "Size": megabytes(*size),
                "Reclaimable": megabytes(*unused),
            });
            format!("{line}\n")
        });
        lines.collect()
    }

    /// Answers the format Ops Manager asks for.
    fn leftovers(&self) -> String {
        let used = CONTAINERS.iter().map(|container| {
            let (name, tag) = container.image.split_once(':').unwrap_or_default();
            json!({
                "type": "image", "repository": name, "tag": tag, "containers": "1",
                "created": "3 weeks ago", "size": "900MB", "own": "400MB",
            })
        });
        let named = |text: &'static str| if text.is_empty() { "<none>" } else { text };
        let unused = self.left().map(|(_, leftover)| {
            json!({
                "type": "image", "repository": named(leftover.name), "tag": named(leftover.tag),
                "containers": "0", "created": leftover.created,
                "size": megabytes(leftover.size), "own": megabytes(leftover.own),
            })
        });
        let others = [
            json!({
                "type": "cache", "size": megabytes(self.build_cache()),
                "inUse": "false", "shared": "false",
            }),
            json!({ "type": "volume", "size": megabytes(VOLUMES) }),
        ];
        let lines = used.chain(unused).chain(others);
        lines.map(|line| format!("{line}\n")).collect()
    }

    /// State and status of a container.
    fn state(&self, index: usize) -> (&'static str, &'static str) {
        match self.changed.get(&index) {
            Some(true) => ("running", "Up 1 second"),
            Some(false) => ("exited", "Exited (0) 1 second ago"),
            None => (CONTAINERS[index].state, CONTAINERS[index].status),
        }
    }

    fn list(&self) -> String {
        CONTAINERS
            .iter()
            .enumerate()
            .map(|(index, container)| {
                let (state, status) = self.state(index);
                let line = json!({
                    "id": id(index),
                    "name": container.name,
                    "image": container.image,
                    "state": state,
                    "status": status,
                    "ports": if state == "running" { container.ports } else { "" },
                    "project": container.project,
                    "service": "",
                });
                format!("{line}\n")
            })
            .collect()
    }

    /// What a person sees, whatever the format asked for.
    fn table(&self) -> String {
        let rows = CONTAINERS.iter().enumerate().map(|(index, container)| {
            let (_, status) = self.state(index);
            let Fixture { name, image, .. } = container;
            format!("{name:<20} {image:<34} {status}\n")
        });
        let header = format!("{:<20} {:<34} STATUS\n", "NAMES", "IMAGE");
        std::iter::once(header).chain(rows).collect()
    }
}

fn megabytes(size: u64) -> String {
    format!("{}MB", size / MB)
}

fn recent_logs(name: &str) -> String {
    if name == "node-exporter" {
        "level=INFO msg=\"Starting node_exporter\" version=1.9.1\n\
         level=ERROR msg=\"listen tcp :9100: bind: address already in use\"\n"
            .repeat(5)
    } else {
        format!("{name} | 200 GET /health 1ms\n").repeat(5)
    }
}

fn id(index: usize) -> String {
    format!("{:064x}", 0xc0ff_ee00_usize + index)
}

fn address(index: usize) -> String {
    format!("172.18.0.{}", usize::from(FIRST_ADDRESS) + index)
}

/// What answers on an address of the host, if a container does.
pub fn service_at(host: &str, port: u32) -> Option<&'static str> {
    let published = format!("127.0.0.1:{port}->");
    let found = CONTAINERS.iter().enumerate().find(|(index, container)| {
        host == address(*index)
            || (["127.0.0.1", "localhost"].contains(&host) && container.ports.contains(&published))
    });
    found.map(|(_, container)| container.name)
}

/// Whether a container runs Postgres.
pub fn is_database(name: &str) -> bool {
    CONTAINERS
        .iter()
        .any(|container| container.name == name && container.image.starts_with("postgres:"))
}

/// Whether a container runs MongoDB.
pub fn is_mongo(name: &str) -> bool {
    CONTAINERS
        .iter()
        .any(|container| container.name == name && container.image.starts_with("mongo:"))
}

/// Whether a container says it is not well.
pub fn is_unhealthy(name: &str) -> bool {
    CONTAINERS
        .iter()
        .any(|container| container.name == name && container.status.contains("(unhealthy)"))
}

/// The containers named in a command line, by name or identifier.
fn named(arguments: &str) -> impl Iterator<Item = usize> {
    (0..CONTAINERS.len()).filter(move |index| {
        arguments
            .split(' ')
            .any(|word| word == CONTAINERS[*index].name || word == id(*index))
    })
}

fn name_of(arguments: &str) -> String {
    let index = named(arguments).next();
    index
        .map_or("unknown", |index| CONTAINERS[index].name)
        .into()
}
