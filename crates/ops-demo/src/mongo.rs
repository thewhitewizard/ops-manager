//! A throwaway MongoDB server, started with a `mongod` of this computer.
//!
//! It listens on the loopback interface only, on a free port, asks for a login,
//! and keeps its data in a folder of its own. Nothing is started when `mongod`
//! is not found: tests that need it are then skipped.

use std::{
    env, fs, io,
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use mongodb::{
    Client,
    bson::{Bson, DateTime, Document, doc, oid::ObjectId},
    options::{ClientOptions, Credential, ServerAddress},
};

/// Points at `mongod`, when it is not found otherwise.
pub const PROGRAM_VARIABLE: &str = "OPS_DEMO_MONGOD";
/// The administrator of every server made here, defined in `admin`.
pub const ADMINISTRATOR: &str = "admin";

/// A running server, stopped when dropped.
pub struct Server {
    pub port: u16,
    pub password: String,
    child: Child,
}

impl Server {
    /// Starts a server keeping its data in `folder`, which is emptied first,
    /// with an administrator. Returns `None` when `mongod` is not found.
    pub async fn start(folder: &Path, password: &str) -> io::Result<Option<Self>> {
        let Some(program) = program() else {
            return Ok(None);
        };
        let data = folder.join("data");
        if data.exists() {
            fs::remove_dir_all(&data)?;
        }
        fs::create_dir_all(&data)?;
        let port = free_port()?;
        let mut child = Command::new(program)
            .arg("--dbpath")
            .arg(&data)
            .args([
                "--port",
                &port.to_string(),
                "--bind_ip",
                "127.0.0.1",
                "--auth",
            ])
            .arg("--logpath")
            .arg(folder.join("server.log"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let started = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            if let Some(status) = child.try_wait()? {
                return Err(io::Error::other(format!("mongod stopped: {status}")));
            }
            if started.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                return Err(io::Error::other("mongod did not start in time"));
            }
            thread::sleep(Duration::from_millis(100));
        }
        let server = Self {
            port,
            password: password.to_owned(),
            child,
        };
        // Allowed once from this computer, while no user exists.
        let anonymous = server.client(None).map_err(io::Error::other)?;
        let command = doc! {
            "createUser": ADMINISTRATOR,
            "pwd": password,
            "roles": [{ "role": "root", "db": "admin" }],
        };
        anonymous
            .database("admin")
            .run_command(command)
            .await
            .map_err(io::Error::other)?;
        Ok(Some(server))
    }

    /// A client logged in as the administrator, or as nobody.
    pub fn client(&self, password: Option<&str>) -> mongodb::error::Result<Client> {
        let mut options = ClientOptions::default();
        options.hosts = vec![ServerAddress::Tcp {
            host: "127.0.0.1".into(),
            port: Some(self.port),
        }];
        options.direct_connection = Some(true);
        if let Some(password) = password {
            let mut credential = Credential::default();
            credential.username = Some(ADMINISTRATOR.into());
            credential.password = Some(password.into());
            credential.source = Some("admin".into());
            options.credential = Some(credential);
        }
        Client::with_options(options)
    }

    /// Fills the `catalog` database of the demo, and gives it a user, defined
    /// in `admin` as the official image does.
    pub async fn load_catalog(&self, user: &str, password: &str) -> mongodb::error::Result<()> {
        let client = self.client(Some(&self.password))?;
        let catalog = client.database("catalog");
        client
            .database("admin")
            .run_command(doc! {
                "createUser": user,
                "pwd": password,
                "roles": [{ "role": "readWrite", "db": "catalog" }],
            })
            .await?;
        let authors: Vec<Document> = AUTHORS
            .iter()
            .map(|(name, country, born)| {
                doc! { "_id": ObjectId::new(), "name": name, "country": country, "born": born }
            })
            .collect();
        let start = DateTime::parse_rfc3339_str("2024-01-08T09:30:00Z").unwrap_or(DateTime::MIN);
        let books: Vec<Document> = (0..240)
            .map(|index: i32| {
                let author = &authors[usize::try_from(index).unwrap_or(0) % authors.len()];
                let (title, genre) = TITLES[usize::try_from(index).unwrap_or(0) % TITLES.len()];
                let edition = index / i32::try_from(TITLES.len()).unwrap_or(1) + 1;
                let mut book = doc! {
                    "title": if edition > 1 { format!("{title} ({edition}e édition)") } else { title.to_owned() },
                    "author": author.get("_id").cloned().unwrap_or(Bson::Null),
                    "genre": genre,
                    "year": 1950 + (index * 7) % 74,
                    "price": f64::from(index % 40) + 4.9,
                    "stock": { "lyon": (index * 3) % 17, "paris": (index * 5) % 11 },
                    "tags": TAGS.iter().skip(usize::try_from(index).unwrap_or(0) % 4).take(2).copied().collect::<Vec<_>>(),
                    "added": DateTime::from_millis(start.timestamp_millis() + i64::from(index) * 86_400_000),
                };
                if index % 9 == 0 {
                    book.insert("isbn", format!("978-2-07-{:06}-{}", 36_000 + index, index % 10));
                }
                book
            })
            .collect();
        catalog.collection("authors").insert_many(authors).await?;
        catalog.collection("books").insert_many(books).await?;
        let orders: Vec<Document> = (0..60)
            .map(|index: i64| {
                let status = STATUSES[usize::try_from(index).unwrap_or(0) % STATUSES.len()];
                doc! {
                    "number": 1000 + index,
                    "customer": format!("customer-{:02}", index % 23),
                    "lines": [{ "book": index % 40, "quantity": index % 3 + 1 }],
                    "status": status,
                    "at": DateTime::from_millis(start.timestamp_millis() + index * 3_600_000 * 7),
                }
            })
            .collect();
        catalog.collection("orders").insert_many(orders).await?;
        catalog
            .run_command(doc! {
                "createIndexes": "books",
                "indexes": [
                    { "key": { "title": 1 }, "name": "title_1" },
                    { "key": { "author": 1, "year": -1 }, "name": "author_1_year_-1" },
                    { "key": { "isbn": 1 }, "name": "isbn_1", "unique": true, "sparse": true },
                ],
            })
            .await?;
        catalog
            .run_command(doc! {
                "create": "books_in_stock",
                "viewOn": "books",
                "pipeline": [
                    { "$match": { "$expr": { "$gt": [{ "$add": ["$stock.lyon", "$stock.paris"] }, 0] } } },
                    { "$project": { "title": 1, "stock": 1 } },
                ],
            })
            .await?;
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const AUTHORS: &[(&str, &str, i32)] = &[
    ("Marguerite Yourcenar", "BE", 1903),
    ("Albert Camus", "FR", 1913),
    ("Ursula K. Le Guin", "US", 1929),
    ("Frank Herbert", "US", 1920),
    ("Annie Ernaux", "FR", 1940),
    ("Italo Calvino", "IT", 1923),
];

const TITLES: &[(&str, &str)] = &[
    ("Mémoires d'Hadrien", "novel"),
    ("L'Étranger", "novel"),
    ("The Left Hand of Darkness", "science fiction"),
    ("Dune", "science fiction"),
    ("Les Années", "memoir"),
    ("Le città invisibili", "novel"),
    ("La Peste", "novel"),
    ("The Dispossessed", "science fiction"),
];

const STATUSES: &[&str] = &["paid", "shipped", "delivered", "cancelled"];

const TAGS: &[&str] = &["classic", "paperback", "translated", "award"];

fn free_port() -> io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// `mongod`: named by a variable, on the path, or where the installer puts it.
fn program() -> Option<PathBuf> {
    let name = format!("mongod{}", env::consts::EXE_SUFFIX);
    if let Some(path) = env::var_os(PROGRAM_VARIABLE) {
        return Some(PathBuf::from(path));
    }
    let on_path = env::var_os("PATH").and_then(|path| {
        env::split_paths(&path)
            .map(|folder| folder.join(&name))
            .find(|program| program.is_file())
    });
    if on_path.is_some() {
        return on_path;
    }
    let root = if cfg!(windows) {
        "C:\\Program Files\\MongoDB\\Server"
    } else {
        "/opt/mongodb"
    };
    let mut found: Vec<PathBuf> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("bin").join(&name))
        .filter(|program| program.is_file())
        .collect();
    found.sort();
    found.pop()
}
