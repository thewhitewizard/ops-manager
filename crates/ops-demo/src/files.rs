//! A small project to browse over SFTP.
//!
//! The files are real, in the temporary directory, for the local shells of the
//! demo to see them too. Links and permissions are made up: Windows has neither.

use std::{
    collections::HashMap,
    fs, io,
    path::PathBuf,
    sync::{OnceLock, atomic::AtomicU32, atomic::Ordering},
};

use russh_sftp::{
    protocol::{
        Attrs, Data, File, FileAttributes, FileMode, Handle, Name, OpenFlags, SftpHandle,
        SftpString, Status, StatusCode, Version,
    },
    server::Handler,
};

/// Where the demo hosts keep the project. Git Bash finds it there as well.
pub const PROJECT: &str = "/tmp/bookshop";
const LINK: (&str, &str) = ("current", "api");
const SECRET: &str = "private";

/// Creates the project once, and returns where it is on this computer.
pub fn project() -> PathBuf {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    let create = || {
        let folder = std::env::temp_dir().join("bookshop");
        if let Err(error) = write_project(&folder) {
            eprintln!("demo files: {error}");
        }
        folder
    };
    FOLDER.get_or_init(create).clone()
}

fn write_project(folder: &std::path::Path) -> io::Result<()> {
    let log: String = (1..=40_000)
        .map(|count| {
            format!(
                "2026-12-14 10:{:02}:{:02} INFO request {count:05} GET /books 200\n",
                count / 60 % 60,
                count % 60
            )
        })
        .collect();
    let files: [(&str, &[u8]); 11] = [
        (
            ".env.example",
            b"DATABASE_URL=postgres://localhost/books\nLOG_LEVEL=info\n",
        ),
        ("README.md", b"# Bookshop\n\nSells books, mostly.\n"),
        ("compose.yaml", COMPOSE.as_bytes()),
        ("logo.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x10"),
        ("api/main.py", MAIN.as_bytes()),
        (
            "api/books/models.py",
            b"class Book:\n    title: str\n    price: float\n",
        ),
        ("api/books/__init__.py", b""),
        ("logs/access.log", log.as_bytes()),
        (
            "logs/error.log",
            b"2026-12-14 10:02:11 ERROR orders: connection refused: db:5432\n",
        ),
        (
            "my notes/to do.txt",
            "Réparer la page des commandes\r\nRelire les logs\r\n".as_bytes(),
        ),
        ("private/key.txt", b"nobody reads this\n"),
    ];
    for (name, content) in files {
        let file = folder.join(name);
        fs::create_dir_all(file.parent().unwrap_or(folder))?;
        // Written once: another demo may be reading it.
        if fs::metadata(&file).map(|known| known.len()).ok() != Some(content.len() as u64) {
            fs::write(file, content)?;
        }
    }
    Ok(())
}

const COMPOSE: &str = "services:
  web:
    image: bookshop/web:2.4
    ports: [\"8080:80\"]
    depends_on: [api]
  api:
    build: ./api
    environment:
      DATABASE_URL: postgres://db/books
  db:
    image: postgres:17
    volumes: [data:/var/lib/postgresql/data]

volumes:
  data:
";
const MAIN: &str = "from fastapi import FastAPI

from books.models import Book

app = FastAPI()


@app.get(\"/books\")
def list_books(page: int = 1) -> list[Book]:
    return Book.all(page=page)


@app.get(\"/health\")
def health():
    return {\"status\": \"ok\"}
";

#[derive(Default)]
pub struct Files {
    /// Folders are emptied once read.
    folders: HashMap<String, Vec<File>>,
    opened: HashMap<String, PathBuf>,
    last: AtomicU32,
}

impl Files {
    fn handle(&self) -> String {
        self.last.fetch_add(1, Ordering::Relaxed).to_string()
    }
}

fn text(handle: &SftpHandle) -> String {
    String::from_utf8_lossy(handle.as_bytes()).into_owned()
}

/// An absolute path without `.`, `..` nor links.
fn resolve(path: &str, follow: bool) -> String {
    let absolute = if path.starts_with('/') {
        path.into()
    } else {
        format!("{PROJECT}/{path}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in absolute.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part if follow && part == LINK.0 => parts.push(LINK.1),
            part => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

fn attributes(path: &str) -> Result<FileAttributes, StatusCode> {
    if path.ends_with(&format!("/{}", LINK.0)) {
        let mut link = FileAttributes::empty();
        link.set_type(FileMode::LNK);
        return Ok(link);
    }
    if path == "/" || path == "/tmp" {
        return Ok(FileAttributes::dummy());
    }
    let metadata = fs::metadata(local(path)?).map_err(|_| StatusCode::NoSuchFile)?;
    Ok((&metadata).into())
}

fn local(path: &str) -> Result<PathBuf, StatusCode> {
    let rest = path.strip_prefix(PROJECT).ok_or(StatusCode::NoSuchFile)?;
    if rest.split('/').any(|part| part == SECRET) {
        return Err(StatusCode::PermissionDenied);
    }
    Ok(project().join(rest.trim_start_matches('/')))
}

fn names(path: &str) -> Result<Vec<String>, StatusCode> {
    match path {
        "/" => return Ok(vec!["tmp".into()]),
        "/tmp" => return Ok(vec!["bookshop".into()]),
        _ => {}
    }
    let entries = fs::read_dir(local(path)?).map_err(|_| StatusCode::NoSuchFile)?;
    let mut names: Vec<_> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    if path == PROJECT {
        names.push(LINK.0.into());
    }
    Ok(names)
}

impl Handler for Files {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn init(
        &mut self,
        _version: u32,
        _extensions: HashMap<String, String>,
    ) -> Result<Version, StatusCode> {
        Ok(Version::new())
    }

    async fn realpath(&mut self, id: u32, path: SftpString) -> Result<Name, StatusCode> {
        let path = resolve(&path.to_string(), true);
        Ok(Name {
            id,
            files: vec![File::dummy(path)],
        })
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let attrs = attributes(&resolve(&path.to_string(), true))?;
        Ok(Attrs { id, attrs })
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let attrs = attributes(&resolve(&path.to_string(), false))?;
        Ok(Attrs { id, attrs })
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, StatusCode> {
        let path = resolve(&path.to_string(), true);
        let files = names(&path)?.into_iter().map(|name| {
            let mut folder = FileAttributes::empty();
            folder.set_type(FileMode::DIR);
            // A private folder still shows in the one that holds it.
            let known = attributes(&format!("{}/{name}", path.trim_end_matches('/')));
            File::new(name, known.unwrap_or(folder))
        });
        let files = files.collect();
        let handle = self.handle();
        self.folders.insert(handle.clone(), files);
        Ok(Handle {
            id,
            handle: handle.into(),
        })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, StatusCode> {
        let files = self
            .folders
            .get_mut(&text(&handle))
            .ok_or(StatusCode::Failure)?;
        if files.is_empty() {
            return Err(StatusCode::Eof);
        }
        Ok(Name {
            id,
            files: std::mem::take(files),
        })
    }

    async fn open(
        &mut self,
        id: u32,
        path: SftpString,
        flags: OpenFlags,
        _attributes: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        if flags.contains(OpenFlags::WRITE) {
            return Err(StatusCode::PermissionDenied);
        }
        let file = local(&resolve(&path.to_string(), true))?;
        let handle = self.handle();
        self.opened.insert(handle.clone(), file);
        Ok(Handle {
            id,
            handle: handle.into(),
        })
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        use std::io::{Read, Seek, SeekFrom};
        let file = self.opened.get(&text(&handle)).ok_or(StatusCode::Failure)?;
        let mut data = Vec::new();
        let mut read = || -> io::Result<()> {
            let mut file = fs::File::open(file)?;
            file.seek(SeekFrom::Start(offset))?;
            file.take(len.into()).read_to_end(&mut data)?;
            Ok(())
        };
        read().map_err(|_| StatusCode::Failure)?;
        if data.is_empty() {
            return Err(StatusCode::Eof);
        }
        Ok(Data { id, data })
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, StatusCode> {
        self.folders.remove(&text(&handle));
        self.opened.remove(&text(&handle));
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
}
