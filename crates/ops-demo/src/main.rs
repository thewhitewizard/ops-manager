//! Starts a few demo hosts and writes an SSH configuration pointing at them.

use std::{error::Error, fs, path::PathBuf};

use ops_demo::{DemoHost, Login, Options, ShellMode, generate_key};
use russh::keys::ssh_key::LineEnding;

const FIRST_PORT: u16 = 42200;
const HOSTS: [&str; 4] = ["atlas", "bookshop-prod", "bookshop-staging", "pi-garage"];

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

    let mut hosts = Vec::new();
    let mut config = String::new();
    for (port, name) in (FIRST_PORT..).zip(HOSTS) {
        let options = Options {
            name: name.into(),
            login: Login::Key(key.public_key().clone()),
            shell: ShellMode::Local,
            docker_needs_sudo: true,
            tmux: name != "atlas",
            // Some servers are stricter than the usual 10.
            max_sessions: if name == "bookshop-staging" { 2 } else { 10 },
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
    tokio::signal::ctrl_c().await?;
    Ok(())
}
