//! Queries a throwaway Postgres server, directly and through a local SSH
//! server. Skipped when Postgres is not installed on this computer.

mod support;

use std::{sync::Arc, time::Duration};

use ops_core::{
    Error,
    database::{Database, Databases, Kind, MemoryVault, ObjectKind, Password, Tls},
    docker::ContainerName,
    tunnel::Target,
};
use ops_demo::postgres::{Cluster, SUPERUSER};
use support::*;
use tempfile::TempDir;
use tokio::time::timeout;

const PASSWORD: &str = "administrator password";

/// A server, or nothing when Postgres is not installed.
fn cluster(folder: &TempDir) -> Option<Cluster> {
    let cluster = Cluster::start(&folder.path().join("postgres"), PASSWORD).unwrap();
    if cluster.is_none() {
        eprintln!("Postgres is not installed: skipped");
    }
    cluster
}

fn direct(port: u16) -> Database {
    Database {
        id: 0,
        name: "local".into(),
        kind: Kind::Postgres,
        via: None,
        target: Target::Address {
            host: "127.0.0.1".into(),
            port,
        },
        user: SUPERUSER.into(),
        database: String::new(),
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
async fn statements_run_read_only_unless_allowed() {
    let bench = Bench::new(trusting()).await;
    let Some(cluster) = cluster(&bench.directory) else {
        return;
    };
    let databases = databases(&bench);
    let id = databases
        .save(direct(cluster.port), Password::Save(PASSWORD.into()))
        .unwrap();
    let session = databases.open(id, None).await.unwrap();
    assert!(
        session.server.starts_with("PostgreSQL "),
        "{}",
        session.server
    );

    let sql = "select 1 as one, null as nothing; select 'a' as letter union all select 'b'";
    let outcome = databases.run(session.session, sql).await.unwrap();
    assert_eq!(outcome.error, None);
    assert_eq!(outcome.results.len(), 2);
    assert_eq!(outcome.results[0].columns, ["one", "nothing"]);
    assert_eq!(outcome.results[0].rows, [[Some("1".into()), None]]);
    assert_eq!(outcome.results[1].count, 2);

    let outcome = databases
        .run(session.session, "create table refused (id int)")
        .await
        .unwrap();
    let error = outcome.error.unwrap();
    assert_eq!(error.code.as_deref(), Some("25006"), "{error:?}");

    let outcome = databases
        .run(session.session, "select 1;\nselect nope from nowhere")
        .await
        .unwrap();
    assert_eq!(outcome.results.len(), 1);
    let error = outcome.error.unwrap();
    assert_eq!(error.position, Some(28), "{error:?}");

    let mut writable = databases.list().unwrap().remove(0);
    writable.writable = true;
    databases.save(writable, Password::Keep).unwrap();
    let session = databases.open(id, None).await.unwrap();
    let sql = "create table kept (id int); insert into kept values (1), (2); \
               do $$ begin raise notice 'hello'; end $$";
    let outcome = databases.run(session.session, sql).await.unwrap();
    assert_eq!(outcome.error, None);
    assert_eq!(outcome.results[1].count, 2);
    assert_eq!(outcome.notices, ["NOTICE: hello"]);
}

#[tokio::test]
async fn long_results_are_cut_and_the_session_goes_on() {
    let bench = Bench::new(trusting()).await;
    let Some(cluster) = cluster(&bench.directory) else {
        return;
    };
    let databases = databases(&bench);
    let id = databases
        .save(direct(cluster.port), Password::Save(PASSWORD.into()))
        .unwrap();
    let session = databases.open(id, None).await.unwrap().session;
    let sql = "select n, repeat('x', 100) from generate_series(1, 5000000) as n";
    let outcome = timeout(PATIENCE, databases.run(session, sql)).await;
    let outcome = outcome.unwrap().unwrap();
    assert!(outcome.cut);
    assert_eq!(outcome.error, None);
    assert!(outcome.results[0].truncated);
    assert_eq!(outcome.results[0].rows.len(), 10_000);

    let outcome = databases.run(session, "select 42").await.unwrap();
    assert_eq!(outcome.results[0].rows, [[Some("42".into())]]);

    // Stopped by the user.
    let databases = Arc::new(databases);
    let running = tokio::spawn({
        let databases = databases.clone();
        async move { databases.run(session, "select pg_sleep(30)").await }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    databases.cancel(session).await.unwrap();
    let outcome = timeout(PATIENCE, running).await.unwrap().unwrap().unwrap();
    assert_eq!(outcome.error.unwrap().code.as_deref(), Some("57014"));
}

#[tokio::test]
async fn a_wrong_password_asks_for_another() {
    let bench = Bench::new(trusting()).await;
    let Some(cluster) = cluster(&bench.directory) else {
        return;
    };
    let databases = databases(&bench);
    let id = databases
        .save(direct(cluster.port), Password::Forget)
        .unwrap();
    let missing = databases.open(id, None).await.unwrap_err();
    assert!(matches!(missing, Error::DatabaseLogin(_)), "{missing:?}");
    let wrong = databases.open(id, Some("nope".into())).await.unwrap_err();
    assert!(matches!(wrong, Error::DatabaseLogin(_)), "{wrong:?}");
    assert!(databases.open(id, Some(PASSWORD.into())).await.is_ok());
}

#[tokio::test]
async fn containers_are_found_and_reached_through_their_host() {
    let folder = tempfile::tempdir().unwrap();
    let Some(cluster) = cluster(&folder) else {
        return;
    };
    cluster
        .run(SUPERUSER, "create table public.books (id serial primary key, title text not null); \
                         create sequence public.tickets; \
                         create view public.titles as select title from public.books; \
                         create function public.twice(n int) returns int language sql as 'select n * 2'")
        .unwrap();
    let bench = Bench::with_database(trusting(), cluster.port).await;
    let databases = databases(&bench);

    let found = databases.candidates("web").await.unwrap();
    let names: Vec<_> = found
        .iter()
        .map(|c| (c.container.name.as_str(), c.kind))
        .collect();
    assert_eq!(
        names,
        [
            ("bookshop-db-1", Kind::Postgres),
            ("catalog-mongo-1", Kind::Mongo)
        ]
    );
    assert_eq!(found[0].user.as_deref(), Some("bookshop"));
    assert_eq!(found[0].database.as_deref(), Some("bookshop"));

    let name = ContainerName::try_from("bookshop-db-1".to_owned()).unwrap();
    let database = Database {
        via: Some("web".into()),
        target: Target::Container { name, port: 5432 },
        ..direct(0)
    };
    assert!(
        databases
            .test(&database, Some(PASSWORD.into()))
            .await
            .unwrap()
            .starts_with("PostgreSQL")
    );
    let id = databases
        .save(database, Password::Save(PASSWORD.into()))
        .unwrap();
    let session = databases.open(id, None).await.unwrap().session;

    let names = databases.names(session).await.unwrap();
    let columns: Vec<_> = names
        .iter()
        .map(|n| (n.relation.as_str(), n.column.as_str()))
        .collect();
    assert_eq!(
        columns,
        [("books", "id"), ("books", "title"), ("titles", "title")]
    );

    let schemas = databases.schemas(session).await.unwrap();
    assert_eq!(schemas[0].name, "public");
    let objects = databases.objects(session, "public").await.unwrap();
    let kinds: Vec<_> = objects.iter().map(|o| (o.name.as_str(), o.kind)).collect();
    assert_eq!(
        kinds,
        [
            ("books", ObjectKind::Table),
            ("tickets", ObjectKind::Sequence),
            ("titles", ObjectKind::View),
            ("twice", ObjectKind::Function)
        ]
    );
    let books = &objects[0];
    assert_eq!(books.qualified, "public.books");
    let columns = databases.columns(session, books.oid).await.unwrap();
    assert!(columns[0].primary && !columns[0].nullable);
    assert_eq!(columns[1].data_type, "text");

    let table = databases
        .definition(session, books.oid, ObjectKind::Table)
        .await
        .unwrap();
    assert!(
        table.starts_with(
            "CREATE TABLE public.books (\n    id integer DEFAULT nextval('books_id_seq'::regclass) NOT NULL,"
        ),
        "{table}"
    );
    assert!(
        table.contains("CONSTRAINT books_pkey PRIMARY KEY (id)"),
        "{table}"
    );
    let view = databases
        .definition(session, objects[2].oid, ObjectKind::View)
        .await
        .unwrap();
    assert!(
        view.starts_with("CREATE OR REPLACE VIEW public.titles AS\n"),
        "{view}"
    );
    let function = databases
        .definition(session, objects[3].oid, ObjectKind::Function)
        .await
        .unwrap();
    assert!(
        function.contains("FUNCTION public.twice(n integer)"),
        "{function}"
    );

    let outcome = databases
        .run(session, "select count(*) from books")
        .await
        .unwrap();
    assert_eq!(outcome.results[0].rows, [[Some("0".into())]]);
}
