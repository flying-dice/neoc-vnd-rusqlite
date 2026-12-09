//! Unit tests of the API in lib.rs, run with Luau embedded (`cargo test --lib --no-default-features`); kept out of
//! lib.rs so that coverage measures the module, not its tests. `neoc_module::module!` adds the declarations and
//! doc-example tests. Every database is `:memory:` or a file in a temporary folder this test owns.

use neoc_module::mlua::prelude::*;

/// A Luau state with the module's table in the global `rusqlite`.
fn engine() -> Lua {
    let lua = neoc_module::testing::lua();
    let exports = crate::rusqlite(&lua).unwrap();
    lua.globals().set("rusqlite", exports).unwrap();
    lua
}

fn eval<T: FromLuaMulti>(code: &str) -> T {
    engine().load(code).eval().unwrap()
}

/// Run a script whose asserts are the test.
fn run(code: &str) {
    engine().load(code).exec().unwrap();
}

#[test]
fn memory_database_opens() {
    run(r#"
        local db, err = rusqlite.open(":memory:")
        assert(err == nil and db ~= nil)
        db:close()
    "#);
}

#[test]
fn a_file_path_opens_and_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sqlite_create.db");
    let lua = engine();
    lua.globals().set("PATH", path.to_str().unwrap()).unwrap();
    lua.load(
        r#"
        local db = assert(rusqlite.open(PATH))
        assert(db:execute("CREATE TABLE IF NOT EXISTS t (id INTEGER)") == 0)
        assert(db:execute("INSERT INTO t VALUES (7)") == 1)
        db:close()
        local again = assert(rusqlite.open(PATH))
        assert(assert(again:query_one("SELECT id FROM t")).id == 7)
        again:close()
    "#,
    )
    .exec()
    .unwrap();
    assert!(path.exists());
}

#[test]
fn a_path_that_cannot_be_opened_is_a_typed_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing").join("x.db");
    let lua = engine();
    lua.globals().set("PATH", path.to_str().unwrap()).unwrap();
    let (kind, same_path, op, text): (String, bool, String, String) = lua
        .load(
            r#"
            local db, err = rusqlite.open(PATH)
            assert(db == nil)
            return err.kind, err.path == PATH, err.op, err.message
        "#,
        )
        .eval()
        .unwrap();
    assert_eq!(kind, "cannot_open");
    assert!(same_path);
    assert_eq!(op, "rusqlite.open");
    assert!(text.starts_with("cannot open "), "{text}");
}

#[test]
fn execute_returns_rows_affected() {
    let (created, inserted, updated): (u64, u64, u64) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local created = assert(db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)"))
        local inserted = assert(db:execute("INSERT INTO t (v) VALUES (?)", "a"))
        db:execute("INSERT INTO t (v) VALUES (?)", "b")
        db:execute("INSERT INTO t (v) VALUES (?)", "a")
        local updated = assert(db:execute("UPDATE t SET v = ? WHERE v = ?", "x", "a"))
        return created, inserted, updated
    "#,
    );
    assert_eq!((created, inserted, updated), (0, 1, 2));
}

#[test]
fn invalid_sql_is_a_typed_error() {
    let (kind, text, code): (String, String, i32) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local n, err = db:execute("NOT VALID SQL")
        assert(n == nil)
        return err.kind, tostring(err), err.code
    "#,
    );
    assert_eq!(kind, "sql");
    assert!(
        text.starts_with("rusqlite.Database:execute: sql: "),
        "{text}"
    );
    assert!(text.contains("syntax error"), "{text}");
    assert_eq!(code, 1);
}

#[test]
fn a_second_statement_is_refused_and_nothing_runs() {
    let (kind, tables, query_kind, one_kind): (String, usize, String, String) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local n, err = db:execute("CREATE TABLE a (x INTEGER); CREATE TABLE b (x INTEGER)")
        assert(n == nil)
        local tables = #assert(db:query("SELECT name FROM sqlite_master WHERE type = 'table'"))
        local rows, query_err = db:query("SELECT 1 AS a; SELECT 2 AS a")
        local row, one_err = db:query_one("SELECT 1 AS a; SELECT 2 AS a")
        assert(rows == nil and row == nil)
        return err.kind, tables, query_err.kind, one_err.kind
    "#,
    );
    assert_eq!(kind, "multiple_statements");
    assert_eq!(tables, 0);
    assert_eq!(query_kind, "multiple_statements");
    assert_eq!(one_kind, "multiple_statements");
}

#[test]
fn separate_calls_run_each_statement() {
    let tables: usize = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        assert(db:execute("CREATE TABLE a (x INTEGER)") == 0)
        assert(db:execute("CREATE TABLE b (x INTEGER)") == 0)
        return #assert(db:query("SELECT name FROM sqlite_master WHERE type = 'table'"))
    "#,
    );
    assert_eq!(tables, 2);
}

#[test]
fn empty_or_comment_only_sql_is_an_error() {
    let (empty, comment): (String, String) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local n, err = db:execute("")
        local n2, err2 = db:execute("-- just a comment")
        assert(n == nil and n2 == nil)
        assert(err2.kind == "empty_sql")
        return tostring(err), tostring(err2)
    "#,
    );
    assert_eq!(
        empty,
        "rusqlite.Database:execute: empty_sql: SQL is empty or comment only"
    );
    assert_eq!(comment, empty);
}

#[test]
fn nil_binds_null() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (a, b, c)")
        -- the only value, a trailing nil, a leading and a trailing nil, a nil in the middle
        assert(db:execute("INSERT INTO t (a) VALUES (?)", nil) == 1)
        assert(db:execute("INSERT INTO t VALUES (?, ?, ?)", 1, 2, nil) == 1)
        assert(db:execute("INSERT INTO t VALUES (?, ?, ?)", nil, 2, nil) == 1)
        assert(db:execute("INSERT INTO t VALUES (?, ?, ?)", 1, nil, 3) == 1)
        local rows = assert(db:query("SELECT a, b, c FROM t ORDER BY rowid"))
        assert(next(rows[1]) == nil)
        assert(rows[2].a == 1 and rows[2].b == 2 and rows[2].c == nil)
        assert(rows[3].a == nil and rows[3].b == 2 and rows[3].c == nil)
        assert(rows[4].a == 1 and rows[4].b == nil and rows[4].c == 3)
        -- a statement binds the same way
        local insert = db:prepare("INSERT INTO t VALUES (?, ?, ?)")
        assert(insert:execute(nil, nil, nil) == 1)
        assert(assert(db:query_one("SELECT count(*) AS n FROM t WHERE a IS NULL AND b IS NULL AND c IS NULL")).n == 2)
        assert(assert(db:query_one("SELECT ? IS NULL AS yes", nil)).yes == 1)
    "#);
}

#[test]
fn a_wrong_number_of_values_is_an_error() {
    let (kind, given, expected, text): (String, u32, u32, String) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (a, b)")
        local n, err = db:execute("INSERT INTO t VALUES (?, ?)", "a", "b", nil)
        assert(n == nil)
        local few, few_err = db:execute("INSERT INTO t VALUES (?, ?)", "a")
        assert(few == nil and few_err.kind == "parameter_count" and few_err.given == 1 and few_err.expected == 2)
        local none, none_err = db:prepare("INSERT INTO t VALUES (?, ?)"):execute()
        assert(none == nil and none_err.kind == "parameter_count" and none_err.given == 0)
        assert(#assert(db:query("SELECT a FROM t")) == 0)
        return err.kind, err.given, err.expected, tostring(err)
    "#,
    );
    assert_eq!((kind.as_str(), given, expected), ("parameter_count", 3, 2));
    assert_eq!(
        text,
        "rusqlite.Database:execute: parameter_count: 3 values were given, the statement has 2 placeholders"
    );
}

#[test]
fn a_parameter_of_another_type_is_refused_as_an_argument() {
    let (text, second): (String, String) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local ok, refused = pcall(db.execute, db, "SELECT ?", {})
        assert(not ok)
        local ok2, refused2 = pcall(db.query, db, "SELECT ?, ?", 1, print)
        local ok3 = pcall(db.execute, db, 5)
        assert(not ok2 and not ok3)
        return tostring(refused), tostring(refused2)
    "#,
    );
    assert!(
        text.contains("rusqlite.Database:execute: argument #2 'params'"),
        "{text}"
    );
    assert!(
        second.contains("rusqlite.Database:query: argument #3 'params'"),
        "{second}"
    );
}

#[test]
fn query_returns_rows_in_order() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)")
        db:execute("INSERT INTO t (v) VALUES (?)", "a")
        db:execute("INSERT INTO t (v) VALUES (?)", "b")
        local rows, err = db:query("SELECT id, v FROM t ORDER BY id")
        assert(err == nil and #rows == 2)
        assert(rows[1].id == 1 and rows[1].v == "a")
        assert(rows[2].id == 2 and rows[2].v == "b")
        local where = assert(db:query("SELECT v FROM t WHERE v = ?", "b"))
        assert(#where == 1 and where[1].v == "b")
        local none = assert(db:query("SELECT * FROM t WHERE id > 99"))
        assert(#none == 0)
    "#);
}

#[test]
fn values_keep_their_types() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (i, r, s, b, f, big)")
        db:execute("INSERT INTO t VALUES (?, ?, ?, ?, ?, ?)", 42, 3.14, "text", "\0\1\2\254\255", true, 2 ^ 70)
        local row = assert(db:query_one(
            "SELECT i, r, s, b, f, big, typeof(i) AS ti, typeof(r) AS tr, typeof(s) AS ts, typeof(b) AS tb, "
                .. "typeof(f) AS tf, typeof(big) AS tbig FROM t"
        ))
        assert(row.i == 42 and row.ti == "integer")
        assert(row.r == 3.14 and row.tr == "real")
        assert(row.s == "text" and row.ts == "text")
        assert(row.b == "\0\1\2\254\255" and row.tb == "blob")
        assert(row.f == 1 and row.tf == "integer")
        assert(row.big == 2 ^ 70 and row.tbig == "real")
    "#);
}

#[test]
fn query_one_returns_the_first_row_or_nil() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)")
        db:execute("INSERT INTO t (v) VALUES (?)", "alice")
        db:execute("INSERT INTO t (v) VALUES (?)", "bob")
        local row, err = db:query_one("SELECT id, v FROM t WHERE id = ?", 1)
        assert(err == nil and row.id == 1 and row.v == "alice")
        local first = assert(db:query_one("SELECT v FROM t ORDER BY id DESC"))
        assert(first.v == "bob")
        local none, none_err = db:query_one("SELECT * FROM t WHERE id = ?", 999)
        assert(none == nil and none_err == nil)
    "#);
}

#[test]
fn a_prepared_statement_runs_many_times() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)")
        local ins = db:prepare("INSERT INTO t (v) VALUES (?)")
        assert(ins:execute("a") == 1)
        assert(ins:execute("b") == 1)
        local rows = assert(db:query("SELECT v FROM t ORDER BY id"))
        assert(rows[1].v == "a" and rows[2].v == "b")
        local sel = db:prepare("SELECT id, v FROM t WHERE v = ?")
        local row = assert(sel:query_one("b"))
        assert(row.id == 2 and row.v == "b")
        local many = assert(sel:query("a"))
        assert(#many == 1 and many[1].v == "a")
        assert(sel:query_one("zzz") == nil)
    "#);
}

#[test]
fn a_prepared_statement_reports_its_own_op() {
    let (kind, op): (String, String) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local bad = db:prepare("NOT VALID SQL")
        local n, err = bad:execute()
        assert(n == nil)
        return err.kind, err.op
    "#,
    );
    assert_eq!(kind, "sql");
    assert_eq!(op, "rusqlite.Statement:execute");
}

#[test]
fn a_constraint_violation_is_its_own_kind() {
    let (kind, code, text): (String, i32, String) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (v TEXT UNIQUE)")
        assert(db:execute("INSERT INTO t VALUES ('a')") == 1)
        local n, err = db:execute("INSERT INTO t VALUES ('a')")
        assert(n == nil)
        return err.kind, err.code, err.message
    "#,
    );
    assert_eq!(kind, "constraint");
    assert_eq!(code, 2067);
    assert!(text.contains("UNIQUE constraint failed: t.v"), "{text}");
}

#[test]
fn execute_of_a_select_is_an_error() {
    let kind: String = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local n, err = db:execute("SELECT 1")
        assert(n == nil)
        return err.kind
    "#,
    );
    assert_eq!(kind, "other");
}

#[test]
fn a_locked_database_is_busy() {
    // Two connections on one temporary file: the first holds a write lock, the second's write is refused. rusqlite
    // waits 5 s by default, so the second connection's busy timeout is set to 0 to keep the test fast.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("busy.db");
    let lua = engine();
    lua.globals().set("PATH", path.to_str().unwrap()).unwrap();
    let kind: String = lua
        .load(
            r#"
            local first = assert(rusqlite.open(PATH))
            local second = assert(rusqlite.open(PATH))
            assert(first:execute("CREATE TABLE t (v)") == 0)
            assert(first:execute("BEGIN IMMEDIATE") == 0)
            assert(second:query("PRAGMA busy_timeout = 0"))
            local n, err = second:execute("BEGIN IMMEDIATE")
            assert(n == nil)
            assert(first:execute("ROLLBACK") == 0)
            first:close()
            second:close()
            return err.kind
        "#,
        )
        .eval()
        .unwrap();
    assert_eq!(kind, "busy");
}

#[test]
fn calls_after_close_fail_and_close_is_idempotent() {
    let (text, statement_kind): (String, String) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local stmt = db:prepare("SELECT 1 AS one")
        db:close()
        db:close()
        local n, err = db:execute("CREATE TABLE t (v)")
        local rows, query_err = db:query("SELECT 1")
        local row, one_err = db:query_one("SELECT 1")
        assert(n == nil and rows == nil and row == nil)
        assert(query_err.kind == "closed" and one_err.kind == "closed")
        local _, statement_err = stmt:query()
        return tostring(err), statement_err.kind
    "#,
    );
    assert_eq!(
        text,
        "rusqlite.Database:execute: closed: database is closed"
    );
    assert_eq!(statement_kind, "closed");
}

#[test]
fn two_columns_of_one_name_keep_the_last() {
    let v: i64 = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        return assert(db:query_one("SELECT 1 AS a, 2 AS a")).a
    "#,
    );
    assert_eq!(v, 2);
}

#[test]
fn a_number_binds_as_integer_or_real_by_its_value() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        local function typeof(value)
            return assert(db:query_one("SELECT typeof(?) AS t", value)).t
        end
        assert(typeof(0) == "integer" and typeof(-7) == "integer" and typeof(3.0) == "integer")
        assert(typeof(0.5) == "real" and typeof(-0.25) == "real")
        -- 2^63 is the first whole number an INTEGER cannot hold; -2^63 is the last it can
        assert(typeof(2 ^ 62) == "integer" and typeof(-(2 ^ 63)) == "integer")
        assert(typeof(2 ^ 63) == "real" and typeof(-(2 ^ 63) - 4096) == "real")
        assert(typeof(math.huge) == "real" and typeof(-math.huge) == "real")
        local nan = assert(db:query_one("SELECT typeof(?) AS t", 0 / 0))
        assert(nan.t == "null")
        assert(typeof(true) == "integer" and assert(db:query_one("SELECT ? AS v", false)).v == 0)
    "#);
}

#[test]
fn text_that_is_not_utf8_reads_back_lossily_and_a_blob_does_not() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (v)")
        -- bound as a blob (not UTF-8), read back byte for byte
        assert(db:execute("INSERT INTO t VALUES (?)", "\255\254") == 1)
        assert(assert(db:query_one("SELECT v FROM t")).v == "\255\254")
        -- TEXT that SQLite holds but is not UTF-8 is read as UTF-8 with the bad bytes replaced
        local text = assert(db:query_one("SELECT CAST(x'ff61' AS TEXT) AS v")).v
        assert(text == "\u{FFFD}a", text)
    "#);
}

#[test]
fn an_empty_string_is_text_and_a_statement_without_columns_has_no_rows() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        local row = assert(db:query_one("SELECT '' AS v, typeof('') AS t"))
        assert(row.v == "" and row.t == "text")
        assert(db:execute("CREATE TABLE t (v)") == 0)
        local rows = assert(db:query("INSERT INTO t VALUES (1)"))
        assert(#rows == 0)
        assert(assert(db:query_one("SELECT count(*) AS n FROM t")).n == 1)
    "#);
}

#[test]
fn integers_past_two_to_the_53_lose_their_low_bits_as_numbers() {
    let (small, big): (f64, f64) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local row = assert(db:query_one("SELECT 9007199254740993 AS big, 9007199254740991 AS small"))
        return row.small, row.big
    "#,
    );
    assert_eq!(small, 9_007_199_254_740_991.0);
    assert_eq!(big, 9_007_199_254_740_992.0);
}

#[test]
fn a_foreign_key_and_a_not_null_are_constraints() {
    let (not_null, foreign): (String, String) = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        assert(db:execute("PRAGMA foreign_keys = ON") == 0)
        assert(db:execute("CREATE TABLE parent (id INTEGER PRIMARY KEY)") == 0)
        assert(db:execute("CREATE TABLE child (id INTEGER PRIMARY KEY, parent INTEGER NOT NULL REFERENCES parent(id))") == 0)
        local _, null_err = db:execute("INSERT INTO child (parent) VALUES (?)", nil)
        local _, fk_err = db:execute("INSERT INTO child (parent) VALUES (?)", 42)
        return null_err.kind, fk_err.kind
    "#,
    );
    assert_eq!(
        (not_null.as_str(), foreign.as_str()),
        ("constraint", "constraint")
    );
}

#[test]
fn a_statement_survives_its_database_value_and_sees_changes_through_the_connection() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        db:execute("CREATE TABLE t (v INTEGER)")
        local count = db:prepare("SELECT count(*) AS n FROM t")
        local insert = db:prepare("INSERT INTO t VALUES (?)")
        -- the statement keeps the connection alive without the database value
        db = nil
        collectgarbage()
        assert(insert:execute(1) == 1 and insert:execute(2) == 1)
        assert(assert(count:query_one()).n == 2)
    "#);
}

#[test]
fn a_prepared_statement_with_a_mistake_fails_on_each_call_and_not_at_prepare() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        local bad = db:prepare("SELEC 1")
        local a, first = bad:query()
        local b, second = bad:query_one()
        assert(a == nil and first.kind == "sql" and first.op == "rusqlite.Statement:query")
        assert(b == nil and second.kind == "sql" and second.op == "rusqlite.Statement:query_one")
    "#);
}

#[test]
fn a_missing_table_is_a_sql_error_and_the_database_stays_usable() {
    run(r#"
        local db = assert(rusqlite.open(":memory:"))
        local rows, err = db:query("SELECT * FROM nope")
        assert(rows == nil and err.kind == "sql" and string.find(err.message, "no such table"))
        assert(assert(db:query_one("SELECT 1 AS one")).one == 1)
    "#);
}

#[test]
fn a_file_uri_is_read_as_one() {
    run(r#"
        local db = assert(rusqlite.open("file:uri_probe?mode=memory&cache=private"))
        assert(db:execute("CREATE TABLE t (v)") == 0)
        db:close()
    "#);
}

#[test]
fn the_error_of_a_wrong_count_names_the_statement_op() {
    let op: String = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local select = db:prepare("SELECT ? AS a, ? AS b")
        local _, err = select:query_one(1)
        assert(err.kind == "parameter_count")
        return err.op
    "#,
    );
    assert_eq!(op, "rusqlite.Statement:query_one");
}

#[test]
fn a_cell_of_every_kind_converts_for_a_row_through_the_rust_api() {
    // The Rust-side conversions, without Lua: what a Param binds as.
    use crate::api::Param;
    use neoc_module::mlua_ir::Bytes;
    use sqlite::types::Value;
    let bound = |param: Param| Value::from(param);
    assert_eq!(bound(Param::Boolean(true)), Value::Integer(1));
    assert_eq!(bound(Param::Number(2.0)), Value::Integer(2));
    assert_eq!(bound(Param::Number(2.5)), Value::Real(2.5));
    assert_eq!(
        bound(Param::Text(Bytes(b"hi".to_vec()))),
        Value::Text("hi".into())
    );
    assert_eq!(
        bound(Param::Text(Bytes(vec![0xff]))),
        Value::Blob(vec![0xff])
    );
}

#[test]
fn every_function_and_method_refuses_an_argument_of_the_wrong_kind_by_name() {
    let refusals: Vec<String> = eval(
        r#"
        local db = assert(rusqlite.open(":memory:"))
        local stmt = db:prepare("SELECT ? AS v")
        local refused = {}
        local function refuse(f, ...)
            local ok, err = pcall(f, ...)
            assert(not ok, "the call was accepted")
            table.insert(refused, tostring(err))
        end
        refuse(rusqlite.open, 5)
        refuse(rusqlite.open)
        refuse(db.execute, db, 5)
        refuse(db.execute, db)
        refuse(db.query, db, {})
        refuse(db.query_one, db, print)
        refuse(db.prepare, db, 5)
        refuse(db.close, 5)
        refuse(db.execute, 5, "SELECT 1")
        refuse(db.query, "not a database", "SELECT 1")
        refuse(db.query_one, {}, "SELECT 1")
        refuse(db.prepare, true, "SELECT 1")
        refuse(stmt.execute, stmt, {})
        refuse(stmt.query, stmt, print)
        refuse(stmt.query_one, stmt, {})
        refuse(stmt.execute, 5)
        refuse(stmt.query, "not a statement")
        refuse(stmt.query_one, db)
        return refused
    "#,
    );
    assert_eq!(refusals.len(), 18);
    for (i, op) in [
        (0, "rusqlite.open: argument #1 'path'"),
        (1, "rusqlite.open: argument #1 'path'"),
        (2, "rusqlite.Database:execute: argument #1 'sql'"),
        (6, "rusqlite.Database:prepare: argument #1 'sql'"),
        (12, "rusqlite.Statement:execute: argument #1 'params'"),
        (13, "rusqlite.Statement:query: argument #1 'params'"),
        (14, "rusqlite.Statement:query_one: argument #1 'params'"),
    ] {
        assert!(refusals[i].contains(op), "{i}: {}", refusals[i]);
    }
}
