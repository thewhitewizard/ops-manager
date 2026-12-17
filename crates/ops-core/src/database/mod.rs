//! Databases the user saved, and the sessions open on them.
//!
//! A database is reached directly from this computer, or through a host: an
//! address it can reach, or a container, whose address is read again each
//! time as Compose gives a new one when it creates the container again.
//! Nothing listens on this computer: the connection goes through an SSH
//! channel. Passwords are kept by a [`Vault`], never in the JSON file.
//!
//! Postgres and MongoDB are known. The MongoDB driver connects by itself:
//! through a host, it goes through a port of this computer that only lives as
//! long as the session (see [`relay`]).

mod catalog;
mod mongo;
mod postgres;
mod relay;
pub mod shell;
mod tls;

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use serde::{Deserialize, Serialize};

pub use catalog::{Column, Name, Object, ObjectKind, Schema};
pub use postgres::{Outcome, QueryError, ResultSet};

use crate::{
    Error, Result,
    docker::Container,
    store::JsonFile,
    tunnel::Target,
    workspace::{Attendance, Workspace, lock},
};

pub type DatabaseId = u32;
pub type SessionId = u32;

/// Keeps passwords out of plain files, in the keychain of the system.
pub trait Vault: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>>;
    fn set(&self, key: &str, secret: &str) -> Result<()>;
    fn delete(&self, key: &str) -> Result<()>;
}

/// Keeps passwords until the program ends.
#[derive(Default)]
pub struct MemoryVault(Mutex<HashMap<String, String>>);

impl Vault for MemoryVault {
    fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(lock(&self.0).get(key).cloned())
    }

    fn set(&self, key: &str, secret: &str) -> Result<()> {
        lock(&self.0).insert(key.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<()> {
        lock(&self.0).remove(key);
        Ok(())
    }
}

/// The kind of server, which decides how to talk to it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    #[default]
    Postgres,
    Mongo,
}

impl Kind {
    /// The port its servers listen on, unless told otherwise.
    pub fn port(self) -> u16 {
        match self {
            Self::Postgres => 5432,
            Self::Mongo => 27017,
        }
    }
}

/// Whether and how the connection is encrypted, besides SSH.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tls {
    /// Through SSH, or on a network the user trusts.
    #[default]
    Off,
    /// Encrypted, whatever certificate the server shows, as `sslmode=require`.
    Required,
    /// Encrypted, with a certificate this computer trusts for that name.
    Verified,
}

/// A database the user saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Database {
    /// Zero for one that was never saved.
    #[serde(default)]
    pub id: DatabaseId,
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    /// The host to go through, or nothing to connect from this computer.
    pub via: Option<String>,
    pub target: Target,
    /// May be empty for MongoDB, which can run without logins.
    pub user: String,
    /// For Postgres, the name of the user when empty. For MongoDB, what `db`
    /// stands for, `test` when empty, as in the shell.
    #[serde(default)]
    pub database: String,
    /// For MongoDB, where the user is defined: `admin` when empty.
    #[serde(default)]
    pub auth_database: String,
    #[serde(default)]
    pub tls: Tls,
    /// Whether statements may change something. Off by default: every
    /// transaction is then read only, unless the user says otherwise in SQL.
    #[serde(default)]
    pub writable: bool,
    /// Whether the vault has its password.
    #[serde(default)]
    pub password_saved: bool,
}

impl Database {
    fn check(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::Missing("a name"));
        }
        if self.kind == Kind::Postgres && self.user.trim().is_empty() {
            return Err(Error::Missing("a user"));
        }
        self.target.check()?;
        match (&self.via, &self.target) {
            (None, Target::Container { .. }) => Err(Error::Database(
                "A container is reached through its host: choose one".into(),
            )),
            (Some(alias), _) if alias.trim().is_empty() => Err(Error::Missing("a host")),
            _ => Ok(()),
        }
    }

    /// Where it is, for the user.
    pub fn place(&self) -> String {
        let target = match &self.target {
            Target::Address { host, port } => format!("{host}:{port}"),
            Target::Container { name, port } => format!("{name}:{port}"),
        };
        match &self.via {
            Some(alias) => format!("{target} on {alias}"),
            None => target,
        }
    }
}

/// How to treat the password when saving a database.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum Password {
    /// Leave the saved one, if any.
    Keep,
    Save(String),
    /// Ask for it each time.
    Forget,
}

/// A container that looks like a database server, and how it was set up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub container: Container,
    pub kind: Kind,
    pub port: u16,
    /// From the environment of the container; never its password.
    pub user: Option<String>,
    pub database: Option<String>,
    /// Where a MongoDB user is defined.
    pub auth_database: Option<String>,
}

/// What an open session tells about its server.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub session: SessionId,
    /// Such as `PostgreSQL 17.2`.
    pub server: String,
}

/// An open session, of either kind.
#[derive(Clone)]
enum Session {
    Postgres(Arc<postgres::Session>),
    Mongo(Arc<mongo::Session>),
}

impl Session {
    async fn open(
        workspace: &Arc<Workspace>,
        database: &Database,
        password: Option<String>,
    ) -> Result<Self> {
        Ok(match database.kind {
            Kind::Postgres => Self::Postgres(Arc::new(
                postgres::Session::open(workspace, database, password).await?,
            )),
            Kind::Mongo => Self::Mongo(Arc::new(
                mongo::Session::open(workspace, database, password).await?,
            )),
        })
    }

    fn server(&self) -> &str {
        match self {
            Self::Postgres(session) => session.server(),
            Self::Mongo(session) => session.server(),
        }
    }
}

/// The saved databases, in `databases.json`, and the open sessions.
pub struct Databases {
    file: JsonFile<Vec<Database>>,
    vault: Arc<dyn Vault>,
    workspace: Arc<Workspace>,
    sessions: Mutex<HashMap<SessionId, Session>>,
    next: AtomicU32,
}

impl Databases {
    pub fn new(data: &Path, workspace: Arc<Workspace>, vault: Arc<dyn Vault>) -> Self {
        Self {
            file: JsonFile::new(data.join("databases.json")),
            vault,
            workspace,
            sessions: Mutex::default(),
            next: AtomicU32::new(1),
        }
    }

    pub fn list(&self) -> Result<Vec<Database>> {
        self.file.read()
    }

    /// Adds a database, or changes the one with the same identifier.
    pub fn save(&self, mut database: Database, password: Password) -> Result<DatabaseId> {
        database.check()?;
        let id = self.file.update(|list| {
            if database.id == 0 {
                database.id = list.iter().map(|known| known.id).max().unwrap_or(0) + 1;
            }
            let known = list.iter().position(|known| known.id == database.id);
            database.password_saved = match (&password, known) {
                (Password::Keep, Some(index)) => list[index].password_saved,
                (Password::Keep | Password::Forget, _) => false,
                (Password::Save(_), _) => true,
            };
            match known {
                Some(index) => list[index] = database.clone(),
                None => list.push(database.clone()),
            }
            Ok(database.id)
        })?;
        match password {
            Password::Keep => {}
            Password::Save(secret) => self.vault.set(&key(id), &secret)?,
            Password::Forget => self.vault.delete(&key(id))?,
        }
        Ok(id)
    }

    pub fn delete(&self, id: DatabaseId) -> Result<()> {
        self.file.update(|list| {
            list.retain(|known| known.id != id);
            Ok(())
        })?;
        self.vault.delete(&key(id))
    }

    /// Connects once with settings that may not be saved, and tells which
    /// server answered. Without a password, uses the saved one.
    pub async fn test(&self, database: &Database, password: Option<String>) -> Result<String> {
        database.check()?;
        let password = match password {
            Some(password) => Some(password),
            None => self.saved_password(database)?,
        };
        let session = Session::open(&self.workspace, database, password).await?;
        Ok(session.server().to_owned())
    }

    /// Opens a session on a saved database. `password` is for one whose
    /// password is not saved.
    pub async fn open(&self, id: DatabaseId, password: Option<String>) -> Result<Opened> {
        let database = self.find(id)?;
        let password = match password {
            Some(password) => Some(password),
            None => self.saved_password(&database)?,
        };
        let session = Session::open(&self.workspace, &database, password).await?;
        let server = session.server().to_owned();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.sessions).insert(id, session);
        Ok(Opened {
            session: id,
            server,
        })
    }

    pub fn close(&self, session: SessionId) {
        let closed = lock(&self.sessions).remove(&session);
        drop(closed);
    }

    pub fn close_all(&self) {
        let closed = std::mem::take(&mut *lock(&self.sessions));
        drop(closed);
    }

    /// Runs one or more statements, and returns the rows of each, up to a
    /// limit. An error stops the next ones. For MongoDB, statements are
    /// written as in its shell, and documents come back as rows.
    pub async fn run(&self, session: SessionId, text: &str) -> Result<Outcome> {
        match self.session(session)? {
            Session::Postgres(session) => session.run(text).await,
            Session::Mongo(session) => Ok(session.run(text).await),
        }
    }

    /// Asks the server to stop what runs in a session.
    pub async fn cancel(&self, session: SessionId) -> Result<()> {
        match self.session(session)? {
            Session::Postgres(session) => session.cancel().await,
            Session::Mongo(session) => {
                session.cancel();
                Ok(())
            }
        }
    }

    /// Schemas of Postgres, databases of MongoDB.
    pub async fn schemas(&self, session: SessionId) -> Result<Vec<Schema>> {
        match self.session(session)? {
            Session::Postgres(session) => catalog::schemas(&*session.client().await?).await,
            Session::Mongo(session) => session.databases().await,
        }
    }

    /// Columns of every table and view, or collections, for completion.
    pub async fn names(&self, session: SessionId) -> Result<Vec<Name>> {
        match self.session(session)? {
            Session::Postgres(session) => catalog::names(&*session.client().await?).await,
            Session::Mongo(session) => session.names().await,
        }
    }

    pub async fn objects(&self, session: SessionId, schema: &str) -> Result<Vec<Object>> {
        match self.session(session)? {
            Session::Postgres(session) => catalog::objects(&*session.client().await?, schema).await,
            Session::Mongo(session) => session.collections(schema).await,
        }
    }

    /// Columns of a table, or indexes of a collection.
    pub async fn columns(&self, session: SessionId, object: u32) -> Result<Vec<Column>> {
        match self.session(session)? {
            Session::Postgres(session) => catalog::columns(&*session.client().await?, object).await,
            Session::Mongo(session) => session.indexes(object).await,
        }
    }

    /// What creates an object, as its server would write it.
    pub async fn definition(
        &self,
        session: SessionId,
        object: u32,
        kind: ObjectKind,
    ) -> Result<String> {
        match self.session(session)? {
            Session::Postgres(session) => {
                catalog::definition(&*session.client().await?, object, kind).await
            }
            Session::Mongo(session) => session.definition(object, kind).await,
        }
    }

    /// Containers of a host that look like database servers. Connects to the
    /// host if needed: the user is there to answer.
    pub async fn candidates(&self, alias: &str) -> Result<Vec<Candidate>> {
        let link = self.workspace.link(alias, Attendance::Attended).await?;
        let containers = link.engine.containers(&link.connection).await?;
        let found: Vec<_> = containers
            .into_iter()
            .filter_map(|container| Some((kind_of(&container.image)?, container)))
            .collect();
        let names: Vec<_> = found
            .iter()
            .filter(|(_, container)| container.state == "running")
            .filter_map(|(_, container)| container.name.clone().try_into().ok())
            .collect();
        let settings = link.engine.settings(&link.connection, &names).await?;
        Ok(found
            .into_iter()
            .map(|(kind, container)| {
                let found = settings.get(&container.name);
                let setting = |name: &str| found.and_then(|found| found.get(name)).cloned();
                let (user, database, auth_database) = match kind {
                    // As the official image does.
                    Kind::Postgres => {
                        let user =
                            setting("POSTGRES_USER").or_else(|| found.map(|_| "postgres".into()));
                        let database = setting("POSTGRES_DB").or_else(|| user.clone());
                        (user, database, None)
                    }
                    // The official image makes its user in admin; Bitnami's
                    // makes one in the database it creates.
                    Kind::Mongo => match setting("MONGODB_USERNAME") {
                        Some(user) => {
                            let database = setting("MONGODB_DATABASE");
                            (Some(user), database.clone(), database)
                        }
                        None => {
                            let user = setting("MONGO_INITDB_ROOT_USERNAME")
                                .or_else(|| setting("MONGODB_ROOT_USER"));
                            let database = setting("MONGO_INITDB_DATABASE")
                                .or_else(|| setting("MONGODB_DATABASE"));
                            (user, database, None)
                        }
                    },
                };
                Candidate {
                    container,
                    kind,
                    port: kind.port(),
                    user,
                    database,
                    auth_database,
                }
            })
            .collect())
    }

    fn find(&self, id: DatabaseId) -> Result<Database> {
        let list = self.list()?;
        let found = list.into_iter().find(|known| known.id == id);
        found.ok_or_else(|| Error::Database("This database is not saved any more".into()))
    }

    fn saved_password(&self, database: &Database) -> Result<Option<String>> {
        if database.id == 0 || !database.password_saved {
            return Ok(None);
        }
        self.vault.get(&key(database.id))
    }

    fn session(&self, id: SessionId) -> Result<Session> {
        let session = lock(&self.sessions).get(&id).cloned();
        session.ok_or_else(|| Error::Database("This session is closed".into()))
    }
}

/// Where the vault keeps the password of a database.
fn key(id: DatabaseId) -> String {
    format!("database-{id}")
}

/// The kind of server an image runs: the official ones or well-known variants.
fn kind_of(image: &str) -> Option<Kind> {
    let name = image.rsplit('/').next().unwrap_or(image);
    let name = name.split([':', '@']).next().unwrap_or(name);
    let postgres = ["postgres", "postgis", "timescaledb", "pgvector"];
    if postgres.iter().any(|known| name.contains(known)) {
        return Some(Kind::Postgres);
    }
    // Not mongo-express, a web page in front of it.
    let mongo = name.contains("mongo") && !name.contains("express") && !name.contains("exporter");
    mongo.then_some(Kind::Mongo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HostKeyStore, prompt::Absent};

    fn database(name: &str) -> Database {
        Database {
            id: 0,
            name: name.into(),
            kind: Kind::Postgres,
            via: None,
            target: Target::Address {
                host: "localhost".into(),
                port: 5432,
            },
            user: "app".into(),
            database: String::new(),
            auth_database: String::new(),
            tls: Tls::Off,
            writable: false,
            password_saved: false,
        }
    }

    fn databases(directory: &Path) -> (Databases, Arc<MemoryVault>) {
        let workspace = Arc::new(Workspace::new(
            directory.join("config"),
            HostKeyStore::new(Vec::new(), directory.join("known_hosts")),
            Arc::new(Absent),
        ));
        let vault = Arc::new(MemoryVault::default());
        (Databases::new(directory, workspace, vault.clone()), vault)
    }

    #[test]
    fn keeps_passwords_in_the_vault_only() {
        let directory = tempfile::tempdir().unwrap();
        let (databases, vault) = databases(directory.path());
        let id = databases
            .save(database("shop"), Password::Save("secret".into()))
            .unwrap();
        let file = std::fs::read_to_string(directory.path().join("databases.json")).unwrap();
        assert!(!file.contains("secret"));
        assert_eq!(vault.get("database-1").unwrap().as_deref(), Some("secret"));

        let mut saved = databases.list().unwrap().remove(0);
        assert!(saved.password_saved);
        saved.name = "Shop".into();
        databases.save(saved.clone(), Password::Keep).unwrap();
        assert!(databases.list().unwrap()[0].password_saved);
        databases.save(saved, Password::Forget).unwrap();
        assert!(!databases.list().unwrap()[0].password_saved);
        assert_eq!(vault.get("database-1").unwrap(), None);

        databases
            .save(database("other"), Password::Save("two".into()))
            .unwrap();
        databases.delete(id).unwrap();
        let names: Vec<_> = databases.list().unwrap();
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].id, 2);
        assert_eq!(vault.get("database-2").unwrap().as_deref(), Some("two"));
    }

    #[test]
    fn refuses_incomplete_settings() {
        let directory = tempfile::tempdir().unwrap();
        let (databases, _) = databases(directory.path());
        let mut nameless = database(" ");
        assert!(databases.save(nameless.clone(), Password::Keep).is_err());
        nameless.name = "shop".into();
        nameless.user = String::new();
        assert!(databases.save(nameless, Password::Keep).is_err());

        let mut container = database("shop");
        container.target = Target::Container {
            name: "db".to_owned().try_into().unwrap(),
            port: 5432,
        };
        assert!(databases.save(container.clone(), Password::Keep).is_err());
        container.via = Some("vps".into());
        assert!(databases.save(container, Password::Keep).is_ok());
    }

    #[test]
    fn recognises_database_images() {
        for image in [
            "postgres:17-alpine",
            "postgis/postgis:16-3.4",
            "timescale/timescaledb:latest-pg16",
            "pgvector/pgvector:pg17",
            "docker.io/library/postgres@sha256:abc",
        ] {
            assert_eq!(kind_of(image), Some(Kind::Postgres), "{image}");
        }
        for image in [
            "mongo:8",
            "mongodb/mongodb-community-server:8.0-ubi8",
            "bitnami/mongodb:7.0",
            "percona/percona-server-mongodb:7.0",
        ] {
            assert_eq!(kind_of(image), Some(Kind::Mongo), "{image}");
        }
        for image in [
            "redis:8-alpine",
            "mongo-express:1",
            "percona/mongodb_exporter:0.40",
        ] {
            assert_eq!(kind_of(image), None, "{image}");
        }
    }

    #[test]
    fn a_mongo_user_is_optional() {
        let directory = tempfile::tempdir().unwrap();
        let (databases, _) = databases(directory.path());
        let mut mongo = database("catalog");
        mongo.kind = Kind::Mongo;
        mongo.user = String::new();
        assert!(databases.save(mongo, Password::Forget).is_ok());
    }

    #[test]
    fn describes_where_it_is() {
        let mut shop = database("shop");
        assert_eq!(shop.place(), "localhost:5432");
        shop.via = Some("vps".into());
        shop.target = Target::Container {
            name: "shop-db-1".to_owned().try_into().unwrap(),
            port: 5432,
        };
        assert_eq!(shop.place(), "shop-db-1:5432 on vps");
    }
}
