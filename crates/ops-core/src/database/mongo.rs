//! A session on a MongoDB server.
//!
//! Text is read as the shell reads it (see [`shell`]), then sent as driver
//! calls. MongoDB has no read-only transactions: a database that does not
//! allow writes has its writing methods refused here, before anything is sent.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_util::{Stream, StreamExt, TryStreamExt};
use mongodb::{
    Client,
    bson::{Bson, Document, doc},
    error::{Error as DriverError, ErrorKind, WriteFailure},
    options::{
        ClientOptions, Credential, Hint, ServerAddress, Tls as DriverTls, TlsOptions,
        UpdateModifications,
    },
};
use tokio_util::sync::CancellationToken;

use super::{
    Column, Database, Name, Object, ObjectKind, Outcome, QueryError, ResultSet, Schema, Tls,
    postgres::shorten,
    relay::Relay,
    shell::{self, Call, Named, Show, Statement},
};
use crate::{
    Error, Result,
    route::Route,
    tunnel::Target,
    workspace::{Workspace, lock},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Documents kept from each statement; the cursor is closed past them.
const MAX_ROWS: usize = 10_000;
/// Text kept from all the documents of a run.
const MAX_TEXT: usize = 64 * 1024 * 1024;
/// Fields shown as columns; documents rarely have more at the top.
const MAX_COLUMNS: usize = 300;
/// Enough for completion.
const MAX_NAMES: usize = 5_000;
/// What `db` stands for when the database names none, as in the shell.
const DEFAULT_DATABASE: &str = "test";

/// Methods that only read, allowed on every database.
const READING: &[&str] = &[
    "find",
    "findOne",
    "aggregate",
    "countDocuments",
    "estimatedDocumentCount",
    "count",
    "distinct",
    "getIndexes",
    "stats",
    "getCollectionNames",
    "getCollectionInfos",
    "getName",
    "runCommand",
    "adminCommand",
];

/// Commands that only read, in lower case.
const READING_COMMANDS: &[&str] = &[
    "aggregate",
    "buildinfo",
    "collstats",
    "connectionstatus",
    "count",
    "currentop",
    "datasize",
    "dbstats",
    "distinct",
    "explain",
    "find",
    "getcmdlineopts",
    "getdefaultrwconcern",
    "getlog",
    "getparameter",
    "hello",
    "hostinfo",
    "ismaster",
    "listcollections",
    "listcommands",
    "listdatabases",
    "listindexes",
    "lockinfo",
    "ping",
    "replsetgetconfig",
    "replsetgetstatus",
    "rolesinfo",
    "serverstatus",
    "top",
    "usersinfo",
    "whatsmyuri",
];

pub(super) struct Session {
    client: Client,
    writable: bool,
    /// The database `db` stands for at first.
    home: String,
    /// The one it stands for now, after `use`.
    current: Mutex<String>,
    running: Mutex<Option<CancellationToken>>,
    /// Collections shown in the tree, by the number they were given.
    objects: Mutex<Vec<(String, String)>>,
    server: String,
    /// Kept for as long as the session: the driver connects through it.
    _relay: Option<Relay>,
}

impl Session {
    pub async fn open(
        workspace: &Arc<Workspace>,
        database: &Database,
        password: Option<String>,
    ) -> Result<Self> {
        let (host, port, relay) = match (&database.via, &database.target) {
            (None, Target::Address { host, port }) => (host.trim().to_owned(), *port, None),
            (None, Target::Container { .. }) => return Err(Error::Missing("a host")),
            (Some(alias), target) => {
                if database.tls == Tls::Verified {
                    return Err(Error::Database(
                        "A certificate cannot be checked through a host: the driver connects to \
                         this computer, not to the name in the certificate. Choose Required."
                            .into(),
                    ));
                }
                let route = Route::open(workspace.clone(), alias, target.clone()).await?;
                let relay = Relay::start(route).await?;
                ("127.0.0.1".to_owned(), relay.port, Some(relay))
            }
        };
        let mut options = ClientOptions::default();
        options.hosts = vec![ServerAddress::Tcp {
            host: host.clone(),
            port: Some(port),
        }];
        // Only this server: the members of a replica set may not be reachable.
        options.direct_connection = Some(true);
        options.app_name = Some("Ops Manager".into());
        options.connect_timeout = Some(CONNECT_TIMEOUT);
        options.server_selection_timeout = Some(CONNECT_TIMEOUT);
        options.max_pool_size = Some(4);
        options.retry_writes = Some(false);
        let user = database.user.trim();
        if !user.is_empty() {
            let source = database.auth_database.trim();
            let mut credential = Credential::default();
            credential.username = Some(user.to_owned());
            credential.password = password;
            credential.source = Some(if source.is_empty() { "admin" } else { source }.to_owned());
            options.credential = Some(credential);
        }
        options.tls = Some(match database.tls {
            Tls::Off => DriverTls::Disabled,
            Tls::Required => {
                let mut tls = TlsOptions::default();
                tls.allow_invalid_certificates = Some(true);
                DriverTls::Enabled(tls)
            }
            Tls::Verified => DriverTls::Enabled(TlsOptions::default()),
        });
        let client = Client::with_options(options).map_err(|error| failure(&error))?;
        let place = format!("{}:{port}", database.place());
        let info = client
            .database("admin")
            .run_command(doc! { "buildInfo": 1 })
            .await
            .map_err(|error| connect_failure(&error, &place))?;
        // `buildInfo` answers without a login: make sure the user gets in.
        if user.is_empty() {
            let listed = client
                .database("admin")
                .run_command(doc! { "listDatabases": 1, "nameOnly": true })
                .await;
            match listed {
                Err(error) if is_unauthorized(&error) => {
                    return Err(Error::Database(
                        "This server asks for a login: add a user to the database".into(),
                    ));
                }
                Err(error) => return Err(connect_failure(&error, &place)),
                Ok(_) => {}
            }
        } else {
            client
                .database("admin")
                .run_command(doc! { "connectionStatus": 1 })
                .await
                .map_err(|error| connect_failure(&error, &place))?;
        }
        let server = match info.get_str("version") {
            Ok(version) => format!("MongoDB {version}"),
            Err(_) => "MongoDB".into(),
        };
        let home = match database.database.trim() {
            "" => DEFAULT_DATABASE.to_owned(),
            name => name.to_owned(),
        };
        Ok(Self {
            client,
            writable: database.writable,
            current: Mutex::new(home.clone()),
            home,
            running: Mutex::default(),
            objects: Mutex::default(),
            server,
            _relay: relay,
        })
    }

    /// Such as `MongoDB 8.0.4`.
    pub fn server(&self) -> &str {
        &self.server
    }

    pub fn cancel(&self) {
        if let Some(token) = lock(&self.running).take() {
            token.cancel();
        }
    }

    pub async fn run(&self, text: &str) -> Outcome {
        let started = Instant::now();
        let mut outcome = Outcome::default();
        let statements = match shell::parse(text) {
            Ok(statements) => statements,
            Err(error) => {
                outcome.error = Some(error_at(text, error.at, error.message));
                return outcome;
            }
        };
        // Nothing runs when one of them would write where it may not.
        if !self.writable {
            for statement in &statements {
                if let Some((at, message)) = refusal(statement) {
                    outcome.error = Some(error_at(text, at, message));
                    return outcome;
                }
            }
        }
        let token = CancellationToken::new();
        *lock(&self.running) = Some(token.clone());
        let mut budget = MAX_TEXT;
        for statement in &statements {
            let ran = tokio::select! {
                ran = self.execute(statement, &mut outcome.notices, &mut budget) => ran,
                () = token.cancelled() => Err(Failure::Stopped),
            };
            match ran {
                Ok(Some(set)) => {
                    outcome.cut |= set.truncated;
                    outcome.results.push(set);
                }
                Ok(None) => {}
                Err(Failure::Stopped) => {
                    outcome.error = Some(QueryError {
                        message: "Stopped before the end".into(),
                        detail: None,
                        hint: None,
                        position: None,
                        code: None,
                    });
                    break;
                }
                Err(Failure::Refused(message)) => {
                    outcome.error = Some(error_at(text, statement.at(), message));
                    break;
                }
                Err(Failure::Driver(error)) => {
                    let (message, code) = describe(&error);
                    let mut error = error_at(text, statement.at(), message);
                    error.code = code;
                    outcome.error = Some(error);
                    break;
                }
            }
        }
        lock(&self.running).take();
        outcome.milliseconds = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);
        outcome
    }

    async fn execute(
        &self,
        statement: &Statement,
        notices: &mut Vec<String>,
        budget: &mut usize,
    ) -> Result<Option<ResultSet>, Failure> {
        match statement {
            Statement::Use { database, .. } => {
                lock(&self.current).clone_from(database);
                notices.push(format!("Switched to {database}"));
                Ok(None)
            }
            Statement::Show {
                what: Show::Databases,
                ..
            } => {
                let reply = self
                    .client
                    .database("admin")
                    .run_command(doc! { "listDatabases": 1 })
                    .await?;
                let databases = documents_in(&reply, "databases");
                Ok(Some(table(databases, false, budget)))
            }
            Statement::Show {
                what: Show::Collections,
                ..
            } => {
                let current = lock(&self.current).clone();
                let names = self
                    .client
                    .database(&current)
                    .list_collection_names()
                    .await?;
                Ok(Some(values_table(
                    "name",
                    names.into_iter().map(Bson::String),
                    budget,
                )))
            }
            Statement::Call(call) => self.call(call, notices, budget).await,
        }
    }

    async fn call(
        &self,
        call: &Call,
        notices: &mut Vec<String>,
        budget: &mut usize,
    ) -> Result<Option<ResultSet>, Failure> {
        let name = match &call.database {
            Some(name) => name.clone(),
            None => lock(&self.current).clone(),
        };
        let database = self.client.database(&name);
        let Named {
            name: method,
            arguments,
            ..
        } = &call.method;
        let Some(collection) = &call.collection else {
            let reply = match method.as_str() {
                "runCommand" => database.run_command(document(arguments, 0)?).await?,
                "adminCommand" => {
                    let admin = self.client.database("admin");
                    admin.run_command(document(arguments, 0)?).await?
                }
                "stats" => database.run_command(doc! { "dbStats": 1 }).await?,
                "getName" => return Ok(Some(values_table("name", [Bson::String(name)], budget))),
                "getCollectionNames" => {
                    let names = database.list_collection_names().await?;
                    return Ok(Some(values_table(
                        "name",
                        names.into_iter().map(Bson::String),
                        budget,
                    )));
                }
                "getCollectionInfos" => {
                    let reply = database.run_command(doc! { "listCollections": 1 }).await?;
                    return Ok(Some(table(
                        first_batch(&reply).unwrap_or_default(),
                        false,
                        budget,
                    )));
                }
                "createCollection" => {
                    let collection = text(arguments, 0, "the name of the collection")?;
                    database.create_collection(&collection).await?;
                    notices.push(format!("Created {collection}"));
                    return Ok(Some(changed(0)));
                }
                other => return Err(unknown(other, "database")),
            };
            // A command that answers with a cursor, such as listCollections.
            let documents = first_batch(&reply).unwrap_or_else(|| vec![reply]);
            return Ok(Some(table(documents, false, budget)));
        };
        check_modifiers(call)?;
        let target = database.collection::<Document>(collection);
        let filter = |index| optional_document(arguments, index);
        let set = match method.as_str() {
            "find" => {
                let mut find = target.find(filter(0)?);
                if let Some(projection) = optional(arguments, 1) {
                    find = find.projection(as_document(projection, "the projection")?);
                }
                for Named {
                    name, arguments, ..
                } in &call.modifiers
                {
                    find = match name.as_str() {
                        "sort" => find.sort(document(arguments, 0)?),
                        "limit" => find.limit(whole(arguments, "a number of documents")?),
                        "skip" => {
                            find.skip(whole(arguments, "a number of documents")?.unsigned_abs())
                        }
                        "projection" => find.projection(document(arguments, 0)?),
                        "hint" => find.hint(hint(arguments)?),
                        "maxTimeMS" => find.max_time(Duration::from_millis(
                            whole(arguments, "milliseconds")?.unsigned_abs(),
                        )),
                        _ => find,
                    };
                }
                read(find.await?, budget).await?
            }
            "findOne" => {
                let mut find = target.find_one(filter(0)?);
                if let Some(projection) = optional(arguments, 1) {
                    find = find.projection(as_document(projection, "the projection")?);
                }
                let found = find.await?;
                table(found.into_iter().collect(), false, budget)
            }
            "aggregate" => read(target.aggregate(pipeline(arguments)?).await?, budget).await?,
            "countDocuments" | "count" => {
                let count = target.count_documents(filter(0)?).await?;
                count_table(count)
            }
            "estimatedDocumentCount" => count_table(target.estimated_document_count().await?),
            "distinct" => {
                let field = text(arguments, 0, "the field")?;
                let values = target.distinct(field, filter(1)?).await?;
                values_table("value", values, budget)
            }
            "getIndexes" => {
                let indexes = database
                    .run_cursor_command(doc! { "listIndexes": collection })
                    .await?;
                read(indexes, budget).await?
            }
            "stats" => {
                let reply = database
                    .run_command(doc! { "collStats": collection })
                    .await?;
                table(vec![reply], false, budget)
            }
            "insertOne" => {
                let inserted = target.insert_one(document(arguments, 0)?).await?;
                notices.push(format!("Inserted {}", shell::write(&inserted.inserted_id)));
                changed(1)
            }
            "insertMany" => {
                let documents = documents(arguments)?;
                let inserted = target.insert_many(documents).await?;
                changed(inserted.inserted_ids.len() as u64)
            }
            "updateOne" | "updateMany" | "replaceOne" => {
                let options = optional(arguments, 2)
                    .map(|options| as_document(options, "the options"))
                    .transpose()?
                    .unwrap_or_default();
                let upsert = options.get_bool("upsert").unwrap_or(false);
                let filter = document(arguments, 0)?;
                let result = match method.as_str() {
                    "replaceOne" => {
                        target
                            .replace_one(filter, document(arguments, 1)?)
                            .upsert(upsert)
                            .await?
                    }
                    "updateOne" => {
                        target
                            .update_one(filter, update(arguments)?)
                            .upsert(upsert)
                            .await?
                    }
                    _ => {
                        target
                            .update_many(filter, update(arguments)?)
                            .upsert(upsert)
                            .await?
                    }
                };
                notices.push(format!(
                    "Matched {}, modified {}",
                    result.matched_count, result.modified_count
                ));
                let upserted = result.upserted_id.is_some();
                if let Some(id) = result.upserted_id {
                    notices.push(format!("Inserted {}", shell::write(&id)));
                }
                changed(result.modified_count + u64::from(upserted))
            }
            "deleteOne" => changed(
                target
                    .delete_one(document(arguments, 0)?)
                    .await?
                    .deleted_count,
            ),
            "deleteMany" => changed(
                target
                    .delete_many(document(arguments, 0)?)
                    .await?
                    .deleted_count,
            ),
            "createIndex" => {
                let keys = document(arguments, 0)?;
                let mut index = optional(arguments, 1)
                    .map(|options| as_document(options, "the options"))
                    .transpose()?
                    .unwrap_or_default();
                if !index.contains_key("name") {
                    index.insert("name", index_name(&keys));
                }
                index.insert("key", keys);
                let command = doc! { "createIndexes": collection, "indexes": [index] };
                database.run_command(command).await?;
                changed(0)
            }
            "dropIndex" => {
                let index = arguments.first().cloned().unwrap_or(Bson::Null);
                let command = doc! { "dropIndexes": collection, "index": index };
                database.run_command(command).await?;
                changed(0)
            }
            "drop" => {
                target.drop().await?;
                notices.push(format!("Dropped {collection}"));
                changed(0)
            }
            other => return Err(unknown(other, "collection")),
        };
        Ok(Some(set))
    }

    pub async fn databases(&self) -> Result<Vec<Schema>> {
        let listed = self.client.list_database_names().await;
        let mut names = match listed {
            Ok(names) => names,
            // Some users may not list them: their own is enough.
            Err(error) if is_unauthorized(&error) => Vec::new(),
            Err(error) => return Err(failure(&error)),
        };
        if !names.contains(&self.home) {
            names.push(self.home.clone());
        }
        names.sort();
        Ok(names.into_iter().map(|name| Schema { name }).collect())
    }

    pub async fn collections(&self, name: &str) -> Result<Vec<Object>> {
        let reply = self
            .client
            .database(name)
            .run_command(
                doc! { "listCollections": 1, "authorizedCollections": true, "nameOnly": false },
            )
            .await
            .map_err(|error| failure(&error))?;
        let mut found: Vec<(String, ObjectKind)> = first_batch(&reply)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|spec| {
                let name = spec.get_str("name").ok()?.to_owned();
                let kind = match spec.get_str("type") {
                    Ok("view") => ObjectKind::View,
                    _ => ObjectKind::Collection,
                };
                Some((name, kind))
            })
            // Kept by the server for itself.
            .filter(|(name, _)| !name.starts_with("system."))
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let mut objects = lock(&self.objects);
        Ok(found
            .into_iter()
            .map(|(collection, kind)| Object {
                oid: register(&mut objects, name, &collection),
                qualified: reference(&self.home, name, &collection),
                name: collection,
                kind,
                arguments: None,
                rows: None,
                bytes: None,
            })
            .collect())
    }

    /// The indexes of a collection, in the place of the columns of a table.
    pub async fn indexes(&self, object: u32) -> Result<Vec<Column>> {
        let (name, collection) = self.object(object)?;
        let database = self.client.database(&name);
        let cursor = database
            .run_cursor_command(doc! { "listIndexes": &collection })
            .await
            .map_err(|error| failure(&error))?;
        let indexes: Vec<Document> = cursor
            .try_collect()
            .await
            .map_err(|error| failure(&error))?;
        Ok(indexes
            .into_iter()
            .map(|index| {
                let name = index.get_str("name").unwrap_or_default().to_owned();
                let keys = index
                    .get_document("key")
                    .map(describe_keys)
                    .unwrap_or_default();
                let mut flags = Vec::new();
                if index.get_bool("unique").unwrap_or(false) {
                    flags.push("unique".to_owned());
                }
                if index.get_bool("sparse").unwrap_or(false) {
                    flags.push("sparse".to_owned());
                }
                if let Some(seconds) = index.get("expireAfterSeconds").and_then(shell::as_i64) {
                    flags.push(format!("expires after {seconds} s"));
                }
                Column {
                    primary: name == "_id_",
                    name,
                    data_type: keys,
                    nullable: true,
                    default: (!flags.is_empty()).then(|| flags.join(", ")),
                }
            })
            .collect())
    }

    /// What makes a collection again: its indexes, or the pipeline of a view.
    pub async fn definition(&self, object: u32, kind: ObjectKind) -> Result<String> {
        let (name, collection) = self.object(object)?;
        let database = self.client.database(&name);
        let base = database_reference(&self.home, &name);
        if kind == ObjectKind::View {
            let reply = database
                .run_command(doc! { "listCollections": 1, "filter": { "name": &collection } })
                .await
                .map_err(|error| failure(&error))?;
            let spec = first_batch(&reply).unwrap_or_default().into_iter().next();
            let options = spec.and_then(|spec| spec.get_document("options").ok().cloned());
            let options = options.unwrap_or_default();
            let source = options.get_str("viewOn").unwrap_or_default();
            let pipeline = options
                .get("pipeline")
                .cloned()
                .unwrap_or(Bson::Array(Vec::new()));
            return Ok(format!(
                "{base}.createView({}, {}, {});\n",
                shell::write_scalar(&Bson::String(collection)),
                shell::write_scalar(&Bson::String(source.to_owned())),
                shell::write(&pipeline),
            ));
        }
        let cursor = database
            .run_cursor_command(doc! { "listIndexes": &collection })
            .await
            .map_err(|error| failure(&error))?;
        let indexes: Vec<Document> = cursor
            .try_collect()
            .await
            .map_err(|error| failure(&error))?;
        let target = reference(&self.home, &name, &collection);
        let mut text = format!("// Indexes of {name}.{collection}\n");
        for mut index in indexes {
            if index.get_str("name") == Ok("_id_") {
                continue;
            }
            let keys = index
                .remove("key")
                .unwrap_or(Bson::Document(Document::new()));
            index.remove("v");
            text.push_str(&format!(
                "{target}.createIndex({}, {});\n",
                shell::write(&keys),
                shell::write(&Bson::Document(index))
            ));
        }
        Ok(text)
    }

    /// Collections of the first database, for completion.
    pub async fn names(&self) -> Result<Vec<Name>> {
        let names = self
            .client
            .database(&self.home)
            .list_collection_names()
            .await
            .map_err(|error| failure(&error))?;
        Ok(names
            .into_iter()
            .take(MAX_NAMES)
            .map(|relation| Name {
                schema: self.home.clone(),
                relation,
                column: String::new(),
            })
            .collect())
    }

    fn object(&self, object: u32) -> Result<(String, String)> {
        let objects = lock(&self.objects);
        let found = usize::try_from(object)
            .ok()
            .and_then(|index| objects.get(index));
        found
            .cloned()
            .ok_or_else(|| Error::Database("Refresh the tree: this collection is not known".into()))
    }
}

fn register(objects: &mut Vec<(String, String)>, database: &str, collection: &str) -> u32 {
    let key = (database.to_owned(), collection.to_owned());
    let index = match objects.iter().position(|known| *known == key) {
        Some(index) => index,
        None => {
            objects.push(key);
            objects.len() - 1
        }
    };
    u32::try_from(index).unwrap_or(u32::MAX)
}

/// How the shell names a database, from the one `db` stands for.
fn database_reference(home: &str, database: &str) -> String {
    if database == home {
        "db".into()
    } else {
        format!(
            "db.getSiblingDB({})",
            shell::write_scalar(&Bson::String(database.into()))
        )
    }
}

/// How the shell names a collection: `db.books`, or longer when needed.
pub(super) fn reference(home: &str, database: &str, collection: &str) -> String {
    let base = database_reference(home, database);
    let plain = collection
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && collection
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !READING.contains(&collection)
        && !["getSiblingDB", "getCollection", "createCollection"].contains(&collection);
    if plain {
        format!("{base}.{collection}")
    } else {
        let quoted = shell::write_scalar(&Bson::String(collection.into()));
        format!("{base}.getCollection({quoted})")
    }
}

/// Why a statement may not run on a database that does not allow writes.
fn refusal(statement: &Statement) -> Option<(usize, String)> {
    let Statement::Call(call) = statement else {
        return None;
    };
    let method = &call.method;
    let read_only = || {
        Some((
            method.at,
            format!(
                "{} writes, and this database is read only: edit it to allow writes",
                method.name
            ),
        ))
    };
    if !READING.contains(&method.name.as_str()) {
        return read_only();
    }
    match method.name.as_str() {
        "aggregate" if writes_out(&method.arguments) => read_only(),
        "runCommand" | "adminCommand" => {
            let Some(Bson::Document(command)) = method.arguments.first() else {
                return None;
            };
            let name = command.keys().next().map(|name| name.to_lowercase());
            let reading = name
                .as_deref()
                .is_some_and(|name| READING_COMMANDS.contains(&name));
            let pipeline = command.get("pipeline").map(std::slice::from_ref);
            if !reading || pipeline.is_some_and(writes_out) {
                Some((
                    method.at,
                    format!(
                        "Ops Manager runs only commands that read on a read-only database, and \
                         does not know {} as one: edit the database to allow writes",
                        name.unwrap_or_default()
                    ),
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Whether a pipeline ends by writing its documents somewhere.
fn writes_out(arguments: &[Bson]) -> bool {
    let stages: Vec<&Bson> = match arguments.first() {
        Some(Bson::Array(stages)) => stages.iter().collect(),
        _ => arguments.iter().collect(),
    };
    stages.iter().any(|stage| {
        matches!(stage, Bson::Document(stage) if stage.contains_key("$out") || stage.contains_key("$merge"))
    })
}

fn check_modifiers(call: &Call) -> Result<(), Failure> {
    let known: &[&str] = match call.method.name.as_str() {
        "find" => &[
            "sort",
            "limit",
            "skip",
            "projection",
            "hint",
            "maxTimeMS",
            "pretty",
            "toArray",
        ],
        _ => &["pretty", "toArray"],
    };
    for modifier in &call.modifiers {
        if !known.contains(&modifier.name.as_str()) {
            return Err(Failure::Refused(format!(
                ".{}() after .{}() is not supported here",
                modifier.name, call.method.name
            )));
        }
    }
    Ok(())
}

enum Failure {
    Stopped,
    Refused(String),
    Driver(DriverError),
}

impl From<DriverError> for Failure {
    fn from(error: DriverError) -> Self {
        Self::Driver(error)
    }
}

fn unknown(method: &str, of: &str) -> Failure {
    Failure::Refused(format!(
        "{method}() is not a method of a {of} that Ops Manager knows"
    ))
}

fn optional(arguments: &[Bson], index: usize) -> Option<&Bson> {
    arguments
        .get(index)
        .filter(|value| !matches!(value, Bson::Null))
}

fn as_document(value: &Bson, what: &str) -> Result<Document, Failure> {
    match value {
        Bson::Document(document) => Ok(document.clone()),
        _ => Err(Failure::Refused(format!("Expected a document for {what}"))),
    }
}

fn document(arguments: &[Bson], index: usize) -> Result<Document, Failure> {
    match arguments.get(index) {
        Some(value) => as_document(value, "this argument"),
        None => Err(Failure::Refused("A document is missing here".into())),
    }
}

fn optional_document(arguments: &[Bson], index: usize) -> Result<Document, Failure> {
    optional(arguments, index).map_or(Ok(Document::new()), |value| {
        as_document(value, "the filter")
    })
}

fn documents(arguments: &[Bson]) -> Result<Vec<Document>, Failure> {
    match arguments.first() {
        Some(Bson::Array(values)) => values
            .iter()
            .map(|value| as_document(value, "each item"))
            .collect(),
        _ => Err(Failure::Refused("Expected a list of documents".into())),
    }
}

fn pipeline(arguments: &[Bson]) -> Result<Vec<Document>, Failure> {
    match arguments.first() {
        Some(Bson::Array(_)) => documents(arguments),
        None => Ok(Vec::new()),
        // Stages given one by one, as older shells took them.
        Some(_) => arguments
            .iter()
            .map(|stage| as_document(stage, "each stage"))
            .collect(),
    }
}

fn update(arguments: &[Bson]) -> Result<UpdateModifications, Failure> {
    match arguments.get(1) {
        Some(Bson::Document(update)) => Ok(UpdateModifications::Document(update.clone())),
        Some(Bson::Array(_)) => Ok(UpdateModifications::Pipeline(documents(&arguments[1..])?)),
        _ => Err(Failure::Refused(
            "Expected the changes, such as { $set: { … } }".into(),
        )),
    }
}

fn text(arguments: &[Bson], index: usize, what: &str) -> Result<String, Failure> {
    match arguments.get(index) {
        Some(Bson::String(text)) => Ok(text.clone()),
        _ => Err(Failure::Refused(format!("Name {what} in quotes"))),
    }
}

fn whole(arguments: &[Bson], what: &str) -> Result<i64, Failure> {
    arguments
        .first()
        .and_then(shell::as_i64)
        .ok_or_else(|| Failure::Refused(format!("Expected {what}")))
}

fn hint(arguments: &[Bson]) -> Result<Hint, Failure> {
    match arguments.first() {
        Some(Bson::String(name)) => Ok(Hint::Name(name.clone())),
        Some(Bson::Document(keys)) => Ok(Hint::Keys(keys.clone())),
        _ => Err(Failure::Refused(
            "Expected the name or the keys of an index".into(),
        )),
    }
}

/// `email_1_year_-1`, as the server names an index.
fn index_name(keys: &Document) -> String {
    let parts: Vec<String> = keys
        .iter()
        .map(|(key, value)| {
            let value = match value {
                Bson::String(text) => text.clone(),
                other => shell::write_scalar(other),
            };
            format!("{key}_{value}")
        })
        .collect();
    parts.join("_")
}

fn describe_keys(keys: &Document) -> String {
    let parts: Vec<String> = keys
        .iter()
        .map(|(key, value)| match value {
            Bson::String(text) => format!("{key} {text}"),
            other => format!("{key} {}", shell::write_scalar(other)),
        })
        .collect();
    parts.join(", ")
}

/// Reads documents up to the limit; the cursor is closed when dropped.
async fn read<S>(cursor: S, budget: &mut usize) -> Result<ResultSet, Failure>
where
    S: Stream<Item = mongodb::error::Result<Document>> + Unpin,
{
    let mut cursor = cursor;
    let mut documents = Vec::new();
    let mut truncated = false;
    while let Some(document) = cursor.next().await {
        if documents.len() >= MAX_ROWS {
            truncated = true;
            break;
        }
        documents.push(document?);
    }
    Ok(table(documents, truncated, budget))
}

fn first_batch(reply: &Document) -> Option<Vec<Document>> {
    let cursor = reply.get_document("cursor").ok()?;
    Some(documents_in(cursor, "firstBatch"))
}

fn documents_in(document: &Document, key: &str) -> Vec<Document> {
    document
        .get_array(key)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_document().cloned())
                .collect()
        })
        .unwrap_or_default()
}

fn changed(count: u64) -> ResultSet {
    ResultSet {
        count,
        ..ResultSet::default()
    }
}

fn count_table(count: u64) -> ResultSet {
    ResultSet {
        columns: vec!["count".into()],
        rows: vec![vec![Some(count.to_string())]],
        count: 1,
        truncated: false,
    }
}

fn values_table(
    column: &str,
    values: impl IntoIterator<Item = Bson>,
    budget: &mut usize,
) -> ResultSet {
    let rows: Vec<Vec<Option<String>>> = values
        .into_iter()
        .take(MAX_ROWS)
        .map(|value| vec![cell(&value, budget)])
        .collect();
    ResultSet {
        columns: vec![column.into()],
        count: rows.len() as u64,
        rows,
        truncated: false,
    }
}

/// Documents as rows: a column for each field at the top, `_id` first.
fn table(documents: Vec<Document>, truncated: bool, budget: &mut usize) -> ResultSet {
    let mut columns: Vec<String> = Vec::new();
    let mut known: HashMap<String, ()> = HashMap::new();
    for document in &documents {
        for key in document.keys() {
            if columns.len() < MAX_COLUMNS && known.insert(key.clone(), ()).is_none() {
                columns.push(key.clone());
            }
        }
    }
    if let Some(index) = columns.iter().position(|column| column == "_id") {
        let id = columns.remove(index);
        columns.insert(0, id);
    }
    let mut truncated = truncated;
    let mut rows = Vec::with_capacity(documents.len());
    for document in &documents {
        if *budget == 0 {
            truncated = true;
            break;
        }
        rows.push(
            columns
                .iter()
                .map(|column| document.get(column).and_then(|value| cell(value, budget)))
                .collect(),
        );
    }
    ResultSet {
        columns,
        count: rows.len() as u64,
        rows,
        truncated,
    }
}

/// A value for a cell: text as it is, documents and arrays as JSON for the
/// reader, other values as the shell writes them.
fn cell(value: &Bson, budget: &mut usize) -> Option<String> {
    let text = match value {
        Bson::Null | Bson::Undefined => return None,
        Bson::String(text) => text.clone(),
        Bson::Int32(number) => number.to_string(),
        Bson::Int64(number) => number.to_string(),
        Bson::Double(number) => shell::write_double(*number),
        Bson::DateTime(date) => shell::write_date(*date),
        Bson::Document(_) | Bson::Array(_) => value.clone().into_relaxed_extjson().to_string(),
        other => shell::write_scalar(other),
    };
    let text = shorten(&text);
    *budget = budget.saturating_sub(text.len());
    Some(text)
}

/// An error placed where the statement starts, counted in characters from 1.
fn error_at(text: &str, at: usize, message: String) -> QueryError {
    let at = at.min(text.len());
    let characters = text.get(..at).map_or(0, |before| before.chars().count());
    QueryError {
        message,
        detail: None,
        hint: None,
        position: u32::try_from(characters + 1).ok(),
        code: None,
    }
}

fn is_unauthorized(error: &DriverError) -> bool {
    matches!(&*error.kind, ErrorKind::Command(command) if command.code == 13)
}

/// What the server said, and its name for the error.
fn describe(error: &DriverError) -> (String, Option<String>) {
    match &*error.kind {
        ErrorKind::Command(command) => (command.message.clone(), Some(command.code_name.clone())),
        ErrorKind::Write(WriteFailure::WriteError(write)) => (
            write.message.clone(),
            write
                .code_name
                .clone()
                .or_else(|| Some(write.code.to_string())),
        ),
        ErrorKind::Write(WriteFailure::WriteConcernError(concern)) => {
            (concern.message.clone(), Some(concern.code_name.clone()))
        }
        ErrorKind::InsertMany(insert) => {
            let first = insert
                .write_errors
                .as_ref()
                .and_then(|errors| errors.first());
            match first {
                Some(write) => (
                    format!("Document {}: {}", write.index + 1, write.message),
                    write
                        .code_name
                        .clone()
                        .or_else(|| Some(write.code.to_string())),
                ),
                None => (error.kind.to_string(), None),
            }
        }
        ErrorKind::Authentication { message, .. } => (message.clone(), None),
        other => (other.to_string(), None),
    }
}

/// Words a failure to connect, from the place the user knows.
fn connect_failure(error: &DriverError, place: &str) -> Error {
    match &*error.kind {
        ErrorKind::ServerSelection { .. } => Error::Unreachable {
            target: place.to_owned(),
            reason: "no MongoDB server answered".into(),
        },
        _ => failure(error),
    }
}

fn failure(error: &DriverError) -> Error {
    match &*error.kind {
        ErrorKind::Authentication { message, .. } => {
            if message.to_lowercase().contains("password") {
                Error::DatabaseLogin("This database asks for a password".into())
            } else {
                Error::DatabaseLogin(message.clone())
            }
        }
        ErrorKind::Command(command) if command.code == 18 => {
            Error::DatabaseLogin(command.message.clone())
        }
        _ => Error::Database(describe(error).0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn statement(text: &str) -> Statement {
        shell::parse(text).unwrap().remove(0)
    }

    #[test]
    fn refuses_writes_on_read_only_databases() {
        for text in [
            "db.books.find({})",
            "db.books.aggregate([{ $match: {} }])",
            "db.runCommand({ ping: 1 })",
            "db.adminCommand({ listDatabases: 1 })",
            "show dbs",
        ] {
            assert_eq!(refusal(&statement(text)), None, "{text}");
        }
        for text in [
            "db.books.insertOne({})",
            "db.books.deleteMany({})",
            "db.books.aggregate([{ $match: {} }, { $out: 'copy' }])",
            "db.runCommand({ drop: 'books' })",
            "db.runCommand({ aggregate: 'books', pipeline: [{ $merge: 'x' }], cursor: {} })",
            "db.books.drop()",
        ] {
            assert!(refusal(&statement(text)).is_some(), "{text}");
        }
    }

    #[test]
    fn names_collections_as_the_shell_does() {
        assert_eq!(reference("shop", "shop", "books"), "db.books");
        assert_eq!(
            reference("shop", "other", "order-items"),
            r#"db.getSiblingDB("other").getCollection("order-items")"#
        );
        assert_eq!(
            reference("shop", "shop", "stats"),
            r#"db.getCollection("stats")"#
        );
    }

    #[test]
    fn lays_documents_out_in_columns() {
        let documents = vec![
            doc! { "title": "Dune", "_id": 1, "tags": ["sf"] },
            doc! { "_id": 2, "year": 1965, "title": null },
        ];
        let mut budget = MAX_TEXT;
        let set = table(documents, false, &mut budget);
        assert_eq!(set.columns, ["_id", "title", "tags", "year"]);
        assert_eq!(
            set.rows[0],
            [
                Some("1".into()),
                Some("Dune".into()),
                Some(r#"["sf"]"#.into()),
                None
            ]
        );
        assert_eq!(set.rows[1][1], None);
        assert_eq!(
            index_name(&doc! { "email": 1, "year": -1 }),
            "email_1_year_-1"
        );
    }
}
