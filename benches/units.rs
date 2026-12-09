//! Unit benches: instructions per call of the module's own methods, counted by callgrind (gungraun), with Luau
//! embedded. Deterministic, so a change of 1% shows. The neoc module kit runs them (`kit units`, and
//! `-- --save-baseline=NAME` / `-- --baseline=NAME` to compare).
//!
//! The database and its rows are bench/workloads.lua's, the ones the kit's bench times against the FFI reference.
//! Each bench builds its Lua state and database in a setup that is not counted, and returns them, so that dropping
//! them is not counted either. Every database is `:memory:`.

use std::hint::black_box;

use gungraun::prelude::*;
use neoc_module::mlua::prelude::*;

const WORKLOADS: &str = include_str!("../bench/workloads.lua");

/// What a bench runs on: its Lua state (dropped after the count), an in-memory database holding workloads.lua's rows,
/// and the SQL and number its call takes.
struct Fixture {
    _lua: Lua,
    db: LuaAnyUserData,
    sql: String,
    number: i64,
}

/// workloads.lua's `name` (a string of it), and the database filled with its rows.
fn fixture(sql_name: &str, number: i64) -> Fixture {
    let lua = neoc_module::testing::lua();
    let exports = rusqlite::rusqlite(&lua).unwrap();
    let workloads: LuaTable = lua.load(WORKLOADS).eval().expect("workloads.lua runs");
    let db: LuaAnyUserData = exports
        .get::<LuaFunction>("open")
        .unwrap()
        .call(":memory:")
        .unwrap();
    workloads
        .get::<LuaFunction>("populate")
        .unwrap()
        .call::<()>(&db)
        .unwrap();
    Fixture {
        sql: workloads.get(sql_name).unwrap(),
        db,
        number,
        _lua: lua,
    }
}

fn querying(rows: i64) -> Fixture {
    fixture("select", rows)
}

fn selecting_one(id: i64) -> Fixture {
    fixture("select_one", id)
}

fn updating(id: i64) -> Fixture {
    fixture("update", id)
}

/// A fixture and a statement made from its SQL.
fn prepared(id: i64) -> (Fixture, LuaAnyUserData) {
    let fixture = selecting_one(id);
    let statement = fixture
        .db
        .call_method("prepare", fixture.sql.as_str())
        .unwrap();
    (fixture, statement)
}

// query: every row of a SELECT, as tables, through the module's method (the SQL is cached after the first call).
#[library_benchmark]
#[bench::small(args = (100), setup = querying)]
#[bench::large(args = (10000), setup = querying)]
fn query(fixture: Fixture) -> (Fixture, LuaValue) {
    let rows: LuaValue = fixture
        .db
        .call_method(
            "query",
            (black_box(fixture.sql.as_str()), black_box(fixture.number)),
        )
        .unwrap();
    (fixture, rows)
}

// query_one: the first row of a SELECT by key.
#[library_benchmark]
#[bench::by_key(args = (5000), setup = selecting_one)]
fn query_one(fixture: Fixture) -> (Fixture, LuaValue) {
    let row: LuaValue = fixture
        .db
        .call_method(
            "query_one",
            (black_box(fixture.sql.as_str()), black_box(fixture.number)),
        )
        .unwrap();
    (fixture, row)
}

// A statement's query_one: the same row, without passing the SQL.
#[library_benchmark]
#[bench::by_key(args = (5000), setup = prepared)]
fn statement_query_one((fixture, statement): (Fixture, LuaAnyUserData)) -> (Fixture, LuaValue) {
    let row: LuaValue = statement
        .call_method("query_one", black_box(fixture.number))
        .unwrap();
    (fixture, row)
}

// execute: an UPDATE of one row, through the module's method.
#[library_benchmark]
#[bench::one_row(args = (5000), setup = updating)]
fn execute(fixture: Fixture) -> (Fixture, LuaValue) {
    let changed: LuaValue = fixture
        .db
        .call_method(
            "execute",
            (
                black_box(fixture.sql.as_str()),
                black_box(7.5),
                black_box(fixture.number),
            ),
        )
        .unwrap();
    (fixture, changed)
}

/// The floor: the rusqlite crate alone, reading the same rows (an in-memory table of the same shape and values)
/// into a Vec, with no Lua. What `query` can approach.
fn connection(rows: i64) -> (sqlite::Connection, i64) {
    let conn = sqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL, score REAL, tag TEXT);
         BEGIN;",
    )
    .unwrap();
    {
        let mut insert = conn
            .prepare("INSERT INTO items (id, name, score, tag) VALUES (?, ?, ?, ?)")
            .unwrap();
        for id in 1..=10_000_i64 {
            let tag = (id % 5 != 0).then(|| format!("tag-{}", id % 7));
            insert
                .execute((id, format!("item-{id}"), id as f64 * 0.25, tag))
                .unwrap();
        }
    }
    conn.execute_batch("COMMIT;").unwrap();
    (conn, rows)
}

type Row = (i64, String, f64, Option<String>);

// rusqlite alone: prepare_cached, bind one value, read every row into a Vec.
#[library_benchmark]
#[bench::small(args = (100), setup = connection)]
#[bench::large(args = (10000), setup = connection)]
fn rusqlite_only((conn, limit): (sqlite::Connection, i64)) -> (sqlite::Connection, Vec<Row>) {
    let rows = {
        let mut stmt = conn
            .prepare_cached("SELECT id, name, score, tag FROM items WHERE id <= ? ORDER BY id")
            .unwrap();
        stmt.query_map([black_box(limit)], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<Result<Vec<Row>, _>>()
        .unwrap()
    };
    (conn, rows)
}

library_benchmark_group!(
    name = units,
    benchmarks = [
        query,
        query_one,
        statement_query_one,
        execute,
        rusqlite_only
    ]
);
main!(library_benchmark_groups = units);
