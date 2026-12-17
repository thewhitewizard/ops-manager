//! What a Postgres database holds, read from its catalog.
//!
//! Objects that belong to an extension are left out: PostGIS alone adds
//! hundreds of functions to `public`.

use serde::{Deserialize, Serialize};
use tokio_postgres::Client;

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Schema {
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ObjectKind {
    Table,
    View,
    MaterializedView,
    ForeignTable,
    Sequence,
    Function,
    Procedure,
    /// Of MongoDB.
    Collection,
}

impl ObjectKind {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "table" => Self::Table,
            "view" => Self::View,
            "materializedView" => Self::MaterializedView,
            "foreignTable" => Self::ForeignTable,
            "sequence" => Self::Sequence,
            "function" => Self::Function,
            "procedure" => Self::Procedure,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Object {
    pub oid: u32,
    pub name: String,
    pub kind: ObjectKind,
    /// The schema and the name, quoted where SQL needs it.
    pub qualified: String,
    /// What a function takes, such as `customer integer, since date`.
    pub arguments: Option<String>,
    /// The estimate of the planner, for tables; unknown before an `ANALYZE`.
    pub rows: Option<i64>,
    /// With indexes and TOAST, in bytes.
    pub bytes: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub primary: bool,
}

/// A column of a table or view, for completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Name {
    pub schema: String,
    pub relation: String,
    pub column: String,
}

/// Enough for completion; a database with more is not typed by hand.
const MAX_NAMES: i64 = 20_000;

const NAMES: &str = "
    select n.nspname::text, c.relname::text, a.attname::text
    from pg_attribute a
    join pg_class c on c.oid = a.attrelid
    join pg_namespace n on n.oid = c.relnamespace
    where c.relkind in ('r', 'p', 'v', 'm', 'f')
      and a.attnum > 0 and not a.attisdropped
      and n.nspname <> 'information_schema' and n.nspname not like 'pg\\_%'
      and has_schema_privilege(n.oid, 'USAGE')
    order by 1, 2, a.attnum
    limit $1";

const SCHEMAS: &str = "
    select n.nspname::text
    from pg_namespace n
    where n.nspname <> 'information_schema' and n.nspname not like 'pg\\_%'
    order by n.nspname <> 'public', n.nspname";

const OBJECTS: &str = "
    select c.oid, c.relname::text, case
             when c.relkind in ('r', 'p') then 'table'
             when c.relkind = 'v' then 'view'
             when c.relkind = 'm' then 'materializedView'
             when c.relkind = 'f' then 'foreignTable'
             else 'sequence'
           end,
           format('%I.%I', n.nspname, c.relname), null::text,
           case when c.relkind in ('r', 'p', 'm') and c.reltuples >= 0
                then c.reltuples::int8 end,
           case when c.relkind in ('r', 'p', 'm') then pg_total_relation_size(c.oid) end
    from pg_class c
    join pg_namespace n on n.oid = c.relnamespace
    where n.nspname = $1
      and c.relkind in ('r', 'p', 'v', 'm', 'f', 'S')
      and not c.relispartition
      and not exists (
        select from pg_depend d
        where d.classid = 'pg_class'::regclass and d.objid = c.oid and d.deptype = 'e')
      -- Sequences of identity and serial columns come with their table.
      and not (c.relkind = 'S' and exists (
        select from pg_depend d
        where d.classid = 'pg_class'::regclass and d.objid = c.oid and d.deptype in ('a', 'i')))
    union all
    select p.oid, p.proname::text,
           case p.prokind when 'p' then 'procedure' else 'function' end,
           format('%I.%I', n.nspname, p.proname),
           pg_get_function_identity_arguments(p.oid), null, null
    from pg_proc p
    join pg_namespace n on n.oid = p.pronamespace
    where n.nspname = $1
      and p.prokind in ('f', 'p')
      and not exists (
        select from pg_depend d
        where d.classid = 'pg_proc'::regclass and d.objid = p.oid and d.deptype = 'e')
    order by 2, 1";

const COLUMNS: &str = "
    select a.attname::text, format_type(a.atttypid, a.atttypmod), not a.attnotnull,
           pg_get_expr(d.adbin, d.adrelid),
           exists (
             select from pg_index i
             where i.indrelid = a.attrelid and i.indisprimary and a.attnum = any(i.indkey))
    from pg_attribute a
    left join pg_attrdef d on d.adrelid = a.attrelid and d.adnum = a.attnum
    where a.attrelid = $1 and a.attnum > 0 and not a.attisdropped
    order by a.attnum";

/// Each column as written in `CREATE TABLE`.
const TABLE_COLUMNS: &str = "
    select format('%I %s', a.attname, format_type(a.atttypid, a.atttypmod))
           || case a.attidentity
                when 'a' then ' GENERATED ALWAYS AS IDENTITY'
                when 'd' then ' GENERATED BY DEFAULT AS IDENTITY'
                else '' end
           || case when a.attgenerated = 's'
                then ' GENERATED ALWAYS AS (' || pg_get_expr(d.adbin, d.adrelid) || ') STORED'
                else coalesce(' DEFAULT ' || pg_get_expr(d.adbin, d.adrelid), '') end
           || case when a.attnotnull then ' NOT NULL' else '' end
    from pg_attribute a
    left join pg_attrdef d on d.adrelid = a.attrelid and d.adnum = a.attnum
    where a.attrelid = $1 and a.attnum > 0 and not a.attisdropped
    order by a.attnum";

/// Not-null constraints, which Postgres 18 lists too, are with the columns.
const CONSTRAINTS: &str = "
    select format('CONSTRAINT %I %s', c.conname, pg_get_constraintdef(c.oid, true))
    from pg_constraint c
    where c.conrelid = $1 and c.contype <> 'n'
    order by case c.contype when 'p' then 0 when 'u' then 1 when 'f' then 2 else 3 end,
             c.conname";

/// Indexes made for a constraint come with it.
const INDEXES: &str = "
    select pg_get_indexdef(i.indexrelid) || ';'
    from pg_index i
    where i.indrelid = $1
      and not exists (select from pg_constraint c where c.conindid = i.indexrelid)
    order by 1";

const NAME: &str = "
    select format('%I.%I', n.nspname, c.relname)
    from pg_class c join pg_namespace n on n.oid = c.relnamespace
    where c.oid = $1";

const VIEW: &str = "select pg_get_viewdef($1::oid, true)";

const FUNCTION: &str = "select pg_get_functiondef($1::oid)";

const SEQUENCE: &str = "
    select format('CREATE SEQUENCE %I.%I AS %s INCREMENT BY %s MINVALUE %s MAXVALUE %s START WITH %s%s;',
                  n.nspname, c.relname, format_type(s.seqtypid, null), s.seqincrement,
                  s.seqmin, s.seqmax, s.seqstart, case when s.seqcycle then ' CYCLE' else '' end)
    from pg_sequence s
    join pg_class c on c.oid = s.seqrelid
    join pg_namespace n on n.oid = c.relnamespace
    where s.seqrelid = $1";

pub(super) async fn schemas(client: &Client) -> Result<Vec<Schema>> {
    let rows = client.query(SCHEMAS, &[]).await.map_err(failure)?;
    Ok(rows.iter().map(|row| Schema { name: row.get(0) }).collect())
}

pub(super) async fn names(client: &Client) -> Result<Vec<Name>> {
    let rows = client.query(NAMES, &[&MAX_NAMES]).await.map_err(failure)?;
    Ok(rows
        .iter()
        .map(|row| Name {
            schema: row.get(0),
            relation: row.get(1),
            column: row.get(2),
        })
        .collect())
}

pub(super) async fn objects(client: &Client, schema: &str) -> Result<Vec<Object>> {
    let rows = client.query(OBJECTS, &[&schema]).await.map_err(failure)?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            Some(Object {
                oid: row.get(0),
                name: row.get(1),
                kind: ObjectKind::parse(row.get(2))?,
                qualified: row.get(3),
                arguments: row.get(4),
                rows: row.get(5),
                bytes: row.get(6),
            })
        })
        .collect())
}

pub(super) async fn columns(client: &Client, object: u32) -> Result<Vec<Column>> {
    let rows = client.query(COLUMNS, &[&object]).await.map_err(failure)?;
    Ok(rows
        .iter()
        .map(|row| Column {
            name: row.get(0),
            data_type: row.get(1),
            nullable: row.get(2),
            default: row.get(3),
            primary: row.get(4),
        })
        .collect())
}

pub(super) async fn definition(client: &Client, object: u32, kind: ObjectKind) -> Result<String> {
    let text = |sql| async move {
        let row = client.query_opt(sql, &[&object]).await.map_err(failure)?;
        let row =
            row.ok_or_else(|| Error::Database("This object does not exist any more".into()))?;
        Ok::<String, Error>(row.get(0))
    };
    let lines = |sql| async move {
        let rows = client.query(sql, &[&object]).await.map_err(failure)?;
        Ok::<Vec<String>, Error>(rows.iter().map(|row| row.get(0)).collect())
    };
    Ok(match kind {
        ObjectKind::Collection => {
            return Err(Error::Database("A collection belongs to MongoDB".into()));
        }
        ObjectKind::Function | ObjectKind::Procedure => {
            format!("{};\n", text(FUNCTION).await?.trim_end())
        }
        ObjectKind::Sequence => format!("{}\n", text(SEQUENCE).await?),
        ObjectKind::View | ObjectKind::MaterializedView => {
            let create = if kind == ObjectKind::View {
                "CREATE OR REPLACE VIEW"
            } else {
                "CREATE MATERIALIZED VIEW"
            };
            let name = text(NAME).await?;
            format!("{create} {name} AS\n{}\n", text(VIEW).await?.trim_end())
        }
        ObjectKind::Table | ObjectKind::ForeignTable => {
            let name = text(NAME).await?;
            let mut parts = lines(TABLE_COLUMNS).await?;
            parts.extend(lines(CONSTRAINTS).await?);
            let mut sql = format!("CREATE TABLE {name} (\n    {}\n);\n", parts.join(",\n    "));
            for index in lines(INDEXES).await? {
                sql.push('\n');
                sql.push_str(&index);
            }
            if !sql.ends_with('\n') {
                sql.push('\n');
            }
            sql
        }
    })
}

fn failure(error: tokio_postgres::Error) -> Error {
    match error.as_db_error() {
        Some(db) => Error::Database(db.message().to_owned()),
        None => Error::Database(error.to_string()),
    }
}
