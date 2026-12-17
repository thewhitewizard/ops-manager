//! Queries a throwaway MongoDB server, directly and through a local SSH
//! server. Skipped when `mongod` is not found on this computer.

mod support;

use std::{sync::Arc, time::Duration};

use ops_core::{
    Error,
    database::{Database, Databases, Kind, MemoryVault, ObjectKind, Password, Tls},
    docker::ContainerName,
    tunnel::Target,
};
use ops_demo::mongo::{ADMINISTRATOR, Server};
use support::*;
use tempfile::TempDir;
use tokio::time::timeout;

const PASSWORD: &str = "administrator password";

/// A server, or nothing when `mongod` is not found.
async fn server(folder: &TempDir) -> Option<Server> {
    let server = Server::start(&folder.path().join("mongo"), PASSWORD)
        .await
        .unwrap();
    if server.is_none() {
        eprintln!("mongod is not found: skipped");
    }
    server
}

fn direct(port: u16) -> Database {
    Database {
        id: 0,
        name: "local".into(),
        kind: Kind::Mongo,
        via: None,
        target: Target::Address {
            host: "127.0.0.1".into(),
            port,
        },
        user: ADMINISTRATOR.into(),
        database: "shop".into(),
        auth_database: String::new(),
        tls: Tls::Off,
        writable: false,
        password_saved: false,
    }
}

fn databases(bench: &Bench) -> Databases {
    Databases::new(
        bench.directory.path(),
        bench.workspace.clone(),
        Arc::new(MemoryVault::default()),
    )
}

#[tokio::test]
async fn writes_are_refused_unless_allowed() {
    let bench = Bench::new(trusting()).await;
    let Some(server) = server(&bench.directory).await else {
        return;
    };
    let databases = databases(&bench);
    let id = databases
        .save(direct(server.port), Password::Save(PASSWORD.into()))
        .unwrap();
    let session = databases.open(id, None).await.unwrap();
    assert!(
        session.server.starts_with("MongoDB 8"),
        "{}",
        session.server
    );
    let session = session.session;

    let outcome = databases
        .run(session, "db.books.insertOne({ title: 'Dune' })")
        .await
        .unwrap();
    let error = outcome.error.unwrap();
    assert!(error.message.contains("read only"), "{error:?}");
    assert_eq!(error.position, Some(10));

    let mut writable = databases.list().unwrap().remove(0);
    writable.writable = true;
    databases.save(writable, Password::Keep).unwrap();
    let session = databases.open(id, None).await.unwrap().session;
    let script = "db.books.insertMany([{ title: 'Dune', year: 1965, tags: ['sf'] },\n\
                  { title: 'Ubik', year: 1969, at: ISODate('2024-05-31') }]);\n\
                  db.books.updateOne({ title: 'Ubik' }, { $set: { year: 1970 } })\n\
                  db.books.find({ year: { $gt: 1960 } }, { _id: 0 }).sort({ year: -1 })";
    let outcome = databases.run(session, script).await.unwrap();
    assert_eq!(outcome.error, None);
    assert_eq!(outcome.results.len(), 3);
    assert_eq!(outcome.results[0].count, 2);
    assert_eq!(outcome.results[1].count, 1);
    assert_eq!(outcome.notices, ["Matched 1, modified 1"]);
    let found = &outcome.results[2];
    assert_eq!(found.columns, ["title", "year", "at", "tags"]);
    assert_eq!(
        found.rows[0],
        [
            Some("Ubik".into()),
            Some("1970".into()),
            Some("2024-05-31T00:00:00Z".into()),
            None
        ]
    );
    assert_eq!(found.rows[1][3].as_deref(), Some(r#"["sf"]"#));

    let outcome = databases
        .run(
            session,
            "db.books.countDocuments({})\ndb.books.find({ year: })",
        )
        .await
        .unwrap();
    // Nothing runs when the text cannot be read.
    assert!(outcome.results.is_empty());
    assert_eq!(outcome.error.unwrap().position, Some(51));

    let outcome = databases
        .run(
            session,
            "db.books.insertOne({ _id: 1 }); db.books.insertOne({ _id: 1 })",
        )
        .await
        .unwrap();
    assert_eq!(outcome.results.len(), 1);
    let error = outcome.error.unwrap();
    assert_eq!(error.code.as_deref(), Some("11000"), "{error:?}");
    assert_eq!(error.position, Some(42));
}

#[tokio::test]
async fn long_results_are_cut_and_runs_can_be_stopped() {
    let bench = Bench::new(trusting()).await;
    let Some(server) = server(&bench.directory).await else {
        return;
    };
    let databases = databases(&bench);
    let mut settings = direct(server.port);
    settings.writable = true;
    let id = databases
        .save(settings, Password::Save(PASSWORD.into()))
        .unwrap();
    let session = databases.open(id, None).await.unwrap().session;
    let many: Vec<String> = (0..12_000).map(|n| format!("{{ n: {n} }}")).collect();
    let insert = format!("db.numbers.insertMany([{}])", many.join(","));
    let outcome = databases.run(session, &insert).await.unwrap();
    assert_eq!(outcome.results[0].count, 12_000);

    let outcome = databases.run(session, "db.numbers.find()").await.unwrap();
    assert!(outcome.cut);
    assert_eq!(outcome.results[0].rows.len(), 10_000);

    let databases = Arc::new(databases);
    let running = tokio::spawn({
        let databases = databases.clone();
        async move {
            let slow = "db.numbers.find({ $where: 'sleep(50) || true' })";
            databases.run(session, slow).await
        }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    databases.cancel(session).await.unwrap();
    let outcome = timeout(PATIENCE, running).await.unwrap().unwrap().unwrap();
    assert_eq!(outcome.error.unwrap().message, "Stopped before the end");

    let outcome = databases
        .run(session, "db.numbers.estimatedDocumentCount()")
        .await;
    assert_eq!(outcome.unwrap().results[0].rows, [[Some("12000".into())]]);
}

#[tokio::test]
async fn a_wrong_password_asks_for_another() {
    let bench = Bench::new(trusting()).await;
    let Some(server) = server(&bench.directory).await else {
        return;
    };
    let databases = databases(&bench);
    let id = databases
        .save(direct(server.port), Password::Forget)
        .unwrap();
    let missing = databases.open(id, None).await.unwrap_err();
    assert!(matches!(missing, Error::DatabaseLogin(_)), "{missing:?}");
    let wrong = databases.open(id, Some("nope".into())).await.unwrap_err();
    assert!(matches!(wrong, Error::DatabaseLogin(_)), "{wrong:?}");
    assert!(databases.open(id, Some(PASSWORD.into())).await.is_ok());

    let mut anonymous = direct(server.port);
    anonymous.user = String::new();
    let refused = databases.test(&anonymous, None).await.unwrap_err();
    assert!(refused.to_string().contains("add a user"), "{refused:?}");
}

#[tokio::test]
async fn containers_are_found_and_reached_through_their_host() {
    let folder = tempfile::tempdir().unwrap();
    let Some(server) = server(&folder).await else {
        return;
    };
    server.load_catalog("catalog", "catalog").await.unwrap();
    let bench = Bench::with_mongo(trusting(), server.port).await;
    let databases = databases(&bench);

    let found = databases.candidates("web").await.unwrap();
    let mongo: Vec<_> = found.iter().filter(|c| c.kind == Kind::Mongo).collect();
    assert_eq!(mongo.len(), 1);
    assert_eq!(mongo[0].container.name, "catalog-mongo-1");
    assert_eq!(mongo[0].port, 27017);
    assert_eq!(mongo[0].user.as_deref(), Some("catalog"));
    assert_eq!(mongo[0].database.as_deref(), Some("catalog"));

    let name = ContainerName::try_from("catalog-mongo-1".to_owned()).unwrap();
    let database = Database {
        via: Some("web".into()),
        target: Target::Container { name, port: 27017 },
        user: "catalog".into(),
        database: "catalog".into(),
        ..direct(0)
    };
    let id = databases
        .save(database, Password::Save("catalog".into()))
        .unwrap();
    let session = databases.open(id, None).await.unwrap().session;

    // Only what the user may read.
    let schemas = databases.schemas(session).await.unwrap();
    let names: Vec<_> = schemas.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["catalog"]);
    let objects = databases.objects(session, "catalog").await.unwrap();
    let kinds: Vec<_> = objects.iter().map(|o| (o.name.as_str(), o.kind)).collect();
    assert_eq!(
        kinds,
        [
            ("authors", ObjectKind::Collection),
            ("books", ObjectKind::Collection),
            ("books_in_stock", ObjectKind::View),
            ("orders", ObjectKind::Collection),
        ]
    );
    let books = &objects[1];
    assert_eq!(books.qualified, "db.books");
    let indexes = databases.columns(session, books.oid).await.unwrap();
    let described: Vec<_> = indexes
        .iter()
        .map(|i| (i.name.as_str(), i.data_type.as_str(), i.default.as_deref()))
        .collect();
    assert_eq!(
        described,
        [
            ("_id_", "_id 1", None),
            ("title_1", "title 1", None),
            ("author_1_year_-1", "author 1, year -1", None),
            ("isbn_1", "isbn 1", Some("unique, sparse")),
        ]
    );
    let view = databases
        .definition(session, objects[2].oid, ObjectKind::View)
        .await
        .unwrap();
    assert!(
        view.starts_with(r#"db.createView("books_in_stock", "books", ["#),
        "{view}"
    );
    let indexes = databases
        .definition(session, books.oid, ObjectKind::Collection)
        .await
        .unwrap();
    assert!(
        indexes.contains(
            r#"db.books.createIndex({ isbn: 1 }, { name: "isbn_1", unique: true, sparse: true });"#
        ),
        "{indexes}"
    );

    let outcome = databases
        .run(
            session,
            "db.books.aggregate([{ $group: { _id: '$genre', n: { $sum: 1 } } }, { $sort: { _id: 1 } }])",
        )
        .await
        .unwrap();
    assert_eq!(outcome.error, None);
    assert_eq!(outcome.results[0].columns, ["_id", "n"]);
    assert_eq!(outcome.results[0].rows.len(), 3);

    let names = databases.names(session).await.unwrap();
    assert!(names.iter().any(|n| n.relation == "books"));
}
