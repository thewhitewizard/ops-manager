//! Just enough of the Docker command line to answer Ops Manager.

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
];

const USAGE: &str = r#"{"Active":"7","Reclaimable":"6.1GB (38%)","Size":"16.2GB","TotalCount":"19","Type":"Images"}
{"Active":"5","Reclaimable":"41.2MB (9%)","Size":"460MB","TotalCount":"8","Type":"Containers"}
{"Active":"4","Reclaimable":"310MB (3%)","Size":"9.4GB","TotalCount":"6","Type":"Local Volumes"}
{"Active":"0","Reclaimable":"5.3GB","Size":"5.3GB","TotalCount":"84","Type":"Build Cache"}
"#;

/// Answers a command line, or returns `None` when it is not about Docker.
pub fn answer(command: &str, needs_sudo: bool) -> Option<Reply> {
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
                list()
            } else {
                table()
            },
            status: 0,
        },
        "info" => Reply::Text {
            text: "/var/lib/docker\n".into(),
            status: 0,
        },
        "system" => Reply::Text {
            text: USAGE.into(),
            status: 0,
        },
        "logs" if arguments.contains(" --follow ") || arguments.contains(" -f ") => {
            Reply::Logs(name_of(arguments))
        }
        "logs" => Reply::Text {
            text: recent_logs(&name_of(arguments)),
            status: 0,
        },
        "exec" => Reply::Shell,
        _ => Reply::Error {
            text: "unknown docker command\n",
            status: 1,
        },
    })
}

fn list() -> String {
    CONTAINERS
        .iter()
        .enumerate()
        .map(|(index, container)| {
            let line = json!({
                "id": id(index),
                "name": container.name,
                "image": container.image,
                "state": container.state,
                "status": container.status,
                "ports": container.ports,
                "project": container.project,
                "service": "",
            });
            format!("{line}\n")
        })
        .collect()
}

/// What a person sees, whatever the format asked for.
fn table() -> String {
    let rows = CONTAINERS.iter().map(|container| {
        let Fixture {
            name,
            image,
            status,
            ..
        } = container;
        format!("{name:<20} {image:<34} {status}\n")
    });
    let header = format!("{:<20} {:<34} STATUS\n", "NAMES", "IMAGE");
    std::iter::once(header).chain(rows).collect()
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

/// The container named in a command line, by name or identifier.
fn name_of(arguments: &str) -> String {
    CONTAINERS
        .iter()
        .enumerate()
        .find(|(index, container)| {
            arguments
                .split(' ')
                .any(|word| word == container.name || word == id(*index))
        })
        .map_or_else(|| "unknown".into(), |(_, container)| container.name.into())
}
