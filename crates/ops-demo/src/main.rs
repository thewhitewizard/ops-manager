//! Starts a few demo hosts and writes an SSH configuration pointing at them.

use std::{error::Error, fs, path::PathBuf};

use ops_demo::{
    DemoHost, Login, Options, ShellMode, generate_key, mongo,
    postgres::{Cluster, SUPERUSER},
};
use russh::keys::ssh_key::LineEnding;

const FIRST_PORT: u16 = 42200;
const HOSTS: [&str; 4] = ["atlas", "bookshop-prod", "bookshop-staging", "pi-garage"];
/// What the user of the bookshop database types: it is all fake.
const BOOKSHOP_PASSWORD: &str = "bookshop";
/// The same, for the catalog in MongoDB.
const CATALOG_PASSWORD: &str = "catalog";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let directory = std::env::args().nth(1).unwrap_or("target/demo".into());
    let directory = std::path::absolute(PathBuf::from(directory))?;
    fs::create_dir_all(&directory)?;

    let key = generate_key();
    let key_path = directory.join("id_ed25519");
    let _ = fs::remove_file(&key_path);
    // Host keys are new on every run, so those remembered last time are stale.
    let _ = fs::remove_file(directory.join("known_hosts"));
    key.write_openssh_file(&key_path, LineEnding::LF)?;

    let database = start_database(&directory.join("postgres"))?;
    let catalog = start_catalog(&directory.join("mongo")).await?;
    let mut hosts = Vec::new();
    let mut config = String::new();
    for (port, name) in (FIRST_PORT..).zip(HOSTS) {
        let options = Options {
            name: name.into(),
            login: Login::Key(key.public_key().clone()),
            shell: ShellMode::Local,
            docker_needs_sudo: name != "atlas",
            tmux: name != "atlas",
            // Some servers are stricter than the usual 10.
            max_sessions: if name == "bookshop-staging" { 2 } else { 10 },
            postgres: database.as_ref().map(|cluster| cluster.port),
            mongo: catalog.as_ref().map(|server| server.port),
            forwarding: name != "atlas",
        };
        let host = DemoHost::start(options, port).await?;
        config.push_str(&format!(
            "Host {name}\n  HostName 127.0.0.1\n  Port {}\n  User deploy\n  \
             IdentityFile \"{}\"\n  IdentitiesOnly yes\n\n",
            host.port,
            key_path.display(),
        ));
        hosts.push(host);
    }
    // A host nobody answers for, to see what a failure looks like.
    config.push_str("Host retired\n  HostName 127.0.0.1\n  Port 9\n  User deploy\n");

    let config_path = directory.join("config");
    fs::write(&config_path, config)?;
    println!("Demo hosts are ready. Start Ops Manager with:");
    println!("  OPS_MANAGER_SSH_CONFIG={}", config_path.display());
    println!("  OPS_MANAGER_DATA_DIR={}", directory.display());
    match &database {
        Some(cluster) => println!(
            "The bookshop-db-1 containers lead to Postgres on port {}: user bookshop, \
             password {BOOKSHOP_PASSWORD}.",
            cluster.port
        ),
        None => println!("Postgres is not installed: the database containers do not answer."),
    }
    match &catalog {
        Some(server) => println!(
            "The catalog-mongo-1 containers lead to MongoDB on port {}: user catalog, \
             password {CATALOG_PASSWORD}.",
            server.port
        ),
        None => println!(
            "mongod is not found (set {}): the catalog-mongo-1 containers do not answer.",
            mongo::PROGRAM_VARIABLE
        ),
    }
    tokio::signal::ctrl_c().await?;
    drop(database);
    drop(catalog);
    Ok(())
}

/// A MongoDB server holding the catalog of the bookshop, if `mongod` is found.
async fn start_catalog(folder: &std::path::Path) -> Result<Option<mongo::Server>, Box<dyn Error>> {
    let Some(server) = mongo::Server::start(folder, "demo-administrator").await? else {
        return Ok(None);
    };
    server.load_catalog("catalog", CATALOG_PASSWORD).await?;
    Ok(Some(server))
}

/// A Postgres server holding the database of the bookshop, if Postgres is
/// installed on this computer.
fn start_database(folder: &std::path::Path) -> Result<Option<Cluster>, Box<dyn Error>> {
    let Some(cluster) = Cluster::start(folder, "demo-administrator")? else {
        return Ok(None);
    };
    cluster.run(
        SUPERUSER,
        &format!("create role bookshop login password '{BOOKSHOP_PASSWORD}'"),
    )?;
    cluster.run(SUPERUSER, "create database bookshop owner bookshop")?;
    cluster.run(
        "bookshop",
        &format!("set role bookshop; {}", include_str!("bookshop.sql")),
    )?;
    Ok(Some(cluster))
}
