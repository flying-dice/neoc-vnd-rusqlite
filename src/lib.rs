//! `require("rusqlite")`: SQLite, over the `rusqlite` crate with its own bundled libsqlite3.
//!
//! The API is an mlua-ir module, so its declarations are generated from these signatures.
//!
//! ```lua
//! local rusqlite = require("@rusqlite")
//! local db = assert(rusqlite.open(":memory:"))
//! db:execute("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)")
//! local n, err = db:execute("INSERT INTO users (name) VALUES (?)", "alice")
//! local rows = assert(db:query("SELECT id, name FROM users"))
//! -- rows[1].id == 1, rows[1].name == "alice"
//! local row = db:query_one("SELECT * FROM users WHERE id = ?", 1)
//!
//! -- For hot paths, prepare once and reuse:
//! local insert = db:prepare("INSERT INTO users (name) VALUES (?)")
//! insert:execute("alice")
//! insert:execute("bob")
//! db:close()
//! ```
//!
//! One statement per call: `execute`, `query` and `query_one` (on a `Database` and on a `Statement`) take exactly
//! one SQL statement. A second statement is the error `multiple_statements`, and SQL that is empty or only a
//! comment is `empty_sql`. There is no `execute_batch`: run a script one statement per call.
//!
//! Parameters: the arguments after the SQL (`db:execute(sql, a, b)`; every argument of `stmt:execute(a, b)`) are
//! the values for the statement's placeholders, in order. A `nil` binds SQL `NULL`, the last one too. As many
//! values as the statement has placeholders, or the error is `parameter_count`. A boolean binds as 0 or 1, a
//! whole number as INTEGER, any other number as REAL, a string as TEXT when it is UTF-8 and as BLOB otherwise.
//!
//! Rows: a row is a table from column name to value. INTEGER and REAL come back as numbers, TEXT and BLOB as
//! strings, `NULL` as `nil` (the key is absent).
//!
//! Blocking: libsqlite3 is a synchronous C library, and a native module of neoc v0.3.0 cannot use mlua's async, so
//! every call blocks the calling coroutine until SQLite returns, as the module always did (the old built-in module
//! was synchronous too). A slow query (a giant SELECT, an fsync-heavy commit on a slow disk) holds the calling
//! worker for as long as it runs.
//!
//! Connection model: a `Database` is one `rusqlite::Connection` behind a mutex, shared with the statements it
//! prepares. Statements go through rusqlite's `prepare_cached`, so the same SQL is parsed once. A `Statement` holds
//! its SQL and shares the database's connection: it takes the same path as `db:execute(sql, ...)`, and saves
//! passing the SQL text from Lua on each call. Closing the database closes the connection for its statements too.
//!
//! The API's rules:
//! - A parameter that is not a boolean, a number or a string (and SQL that is not a string) is refused as an argument.
//! - A failure is a typed error: `OpenError` (`cannot_open`) and `Error` (`closed`, `multiple_statements`, `empty_sql`,
//!   `parameter_count`, `constraint`, `busy`, `sql`, `other`).
//! - A statement's errors name `rusqlite.Statement:execute` (and so on) as their `op`.

use neoc_module::{mlua, mlua_ir};

/// SQLite for neoc, over the rusqlite crate.
#[mlua_ir::module("rusqlite")]
mod api {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::{mlua, mlua_ir};
    use mlua::{Lua, Value};
    use mlua_ir::ir::Ty;
    use mlua_ir::{Bytes, IntoLuaRet, LuaError, Object, OneOf, Registry, Shape, Variadic};
    use parking_lot::{MappedMutexGuard, Mutex, MutexGuard};
    use serde::Serialize;
    use sqlite::types::{Value as SqlValue, ValueRef};
    use sqlite::{ErrorCode, OpenFlags};

    /// A value bound to a placeholder. A boolean binds as 0 or 1, a whole number as INTEGER, any other number as
    /// REAL, a string as TEXT when it is UTF-8 and as BLOB otherwise.
    #[derive(Debug, Clone, OneOf)]
    pub enum Param {
        /// 0 or 1.
        Boolean(bool),
        /// INTEGER when whole, REAL otherwise.
        Number(f64),
        /// TEXT when UTF-8, BLOB otherwise.
        Text(Bytes),
    }

    /// A value of a row. INTEGER and REAL are numbers, TEXT and BLOB are strings.
    #[derive(Debug, Clone, OneOf)]
    pub enum Cell {
        /// An INTEGER or REAL column.
        Number(f64),
        /// A TEXT or BLOB column, byte for byte.
        Text(Bytes),
    }

    /// A row: column name to value. A `NULL` column is absent (`nil`). The names are the statement's, shared by every
    /// row of one call; a name that two columns share is set twice, so the last column keeps it.
    pub struct Row(Vec<(Arc<str>, Cell)>);

    impl Shape for Row {
        fn shape(registry: &mut Registry) -> Ty {
            HashMap::<String, Cell>::shape(registry)
        }
    }

    impl IntoLuaRet for Row {
        fn into_lua_ret(self, lua: &Lua, op: &'static str) -> mlua::Result<Value> {
            let table = lua.create_table_with_capacity(0, self.0.len())?;
            for (name, cell) in self.0 {
                table.raw_set(&*name, cell.into_lua_ret(lua, op)?)?;
            }
            Ok(Value::Table(table))
        }
    }

    /// Why a database could not be opened.
    #[derive(Debug, Serialize, thiserror::Error, LuaError)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum OpenError {
        /// The file cannot be opened or created, or is not a database path SQLite accepts.
        #[error("cannot open {path}: {reason}")]
        CannotOpen {
            /// The path as given.
            path: String,
            /// What SQLite said.
            reason: String,
        },
    }

    /// Why a statement failed.
    #[derive(Debug, Serialize, thiserror::Error, LuaError)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum Error {
        /// `close` was called on this database.
        #[error("database is closed")]
        Closed,
        /// The SQL holds more than one statement. Nothing was run.
        #[error("multiple statements provided: run one statement per call")]
        MultipleStatements,
        /// The SQL is empty or only a comment.
        #[error("SQL is empty or comment only")]
        EmptySql,
        /// The call gave more or fewer values than the statement has placeholders. Nothing was run.
        #[error("{given} values were given, the statement has {expected} placeholders")]
        ParameterCount {
            /// How many values the call gave, `nil`s included.
            given: u32,
            /// How many placeholders the statement has.
            expected: u32,
        },
        /// A constraint refused the change: UNIQUE, NOT NULL, CHECK, FOREIGN KEY, PRIMARY KEY.
        #[error("{reason}")]
        Constraint {
            /// What SQLite said, naming the constraint.
            reason: String,
            /// SQLite's extended result code (2067 is `SQLITE_CONSTRAINT_UNIQUE`).
            code: i32,
        },
        /// The database or a table is locked by another connection.
        #[error("{reason}")]
        Busy {
            /// What SQLite said.
            reason: String,
        },
        /// SQLite refused the statement: a syntax error, a missing table, a full disk.
        #[error("{reason}")]
        Sql {
            /// What SQLite said.
            reason: String,
            /// SQLite's extended result code.
            code: i32,
        },
        /// Anything else: `execute` given a statement that returns rows, a value SQLite cannot hold.
        #[error("{reason}")]
        Other {
            /// What went wrong.
            reason: String,
        },
    }

    impl From<sqlite::Error> for Error {
        fn from(error: sqlite::Error) -> Self {
            let reason = error.to_string();
            match error {
                sqlite::Error::MultipleStatement => Error::MultipleStatements,
                sqlite::Error::Empty => Error::EmptySql,
                sqlite::Error::SqliteFailure(failure, _) => match failure.code {
                    ErrorCode::ConstraintViolation => Error::Constraint {
                        reason,
                        code: failure.extended_code,
                    },
                    ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => Error::Busy { reason },
                    _ => Error::Sql {
                        reason,
                        code: failure.extended_code,
                    },
                },
                sqlite::Error::SqlInputError { error: failure, .. } => Error::Sql {
                    reason,
                    code: failure.extended_code,
                },
                _ => Error::Other { reason },
            }
        }
    }

    /// A rusqlite connection behind a mutex. `None` once `close` has dropped it.
    struct SharedConn(Mutex<Option<sqlite::Connection>>);

    impl SharedConn {
        /// Lock the connection, or report that the database was closed.
        fn lock(&self) -> Result<MappedMutexGuard<'_, sqlite::Connection>, Error> {
            MutexGuard::try_map(self.0.lock(), Option::as_mut).map_err(|_| Error::Closed)
        }

        /// Drop the connection (rusqlite closes it); later calls report `closed`.
        fn close(&self) {
            drop(self.0.lock().take());
        }

        fn execute(&self, sql: &str, params: Vec<Option<Param>>) -> Result<u64, Error> {
            let conn = self.lock()?;
            let mut stmt = conn.prepare_cached(sql)?;
            let values = bind(&stmt, params)?;
            let changed = stmt.execute(sqlite::params_from_iter(values))?;
            Ok(changed as u64)
        }

        fn query(&self, sql: &str, params: Vec<Option<Param>>) -> Result<Vec<Row>, Error> {
            let conn = self.lock()?;
            let mut stmt = conn.prepare_cached(sql)?;
            let names = column_names(&stmt);
            let values = bind(&stmt, params)?;
            let mut rows = stmt.query(sqlite::params_from_iter(values))?;
            let mut out = Vec::new();
            while let Some(row) = rows.next()? {
                out.push(read_row(row, &names)?);
            }
            Ok(out)
        }

        fn query_one(&self, sql: &str, params: Vec<Option<Param>>) -> Result<Option<Row>, Error> {
            let conn = self.lock()?;
            let mut stmt = conn.prepare_cached(sql)?;
            let names = column_names(&stmt);
            let values = bind(&stmt, params)?;
            let mut rows = stmt.query(sqlite::params_from_iter(values))?;
            Ok(rows.next()?.map(|row| read_row(row, &names)).transpose()?)
        }
    }

    /// One value for each of the statement's placeholders, `NULL` for a `nil`.
    fn bind(
        stmt: &sqlite::Statement<'_>,
        params: Vec<Option<Param>>,
    ) -> Result<Vec<SqlValue>, Error> {
        let expected = stmt.parameter_count();
        if params.len() != expected {
            let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
            return Err(Error::ParameterCount {
                given: count(params.len()),
                expected: count(expected),
            });
        }
        Ok(params
            .into_iter()
            .map(|param| param.map_or(SqlValue::Null, SqlValue::from))
            .collect())
    }

    /// 2^63: the first whole number past what an INTEGER holds.
    const INTEGER_END: f64 = 9_223_372_036_854_775_808.0;

    impl From<Param> for SqlValue {
        fn from(param: Param) -> Self {
            match param {
                Param::Boolean(flag) => SqlValue::Integer(i64::from(flag)),
                Param::Number(number)
                    if number.fract() == 0.0 && (-INTEGER_END..INTEGER_END).contains(&number) =>
                {
                    // whole and in range: the cast is exact
                    #[allow(clippy::cast_possible_truncation)]
                    SqlValue::Integer(number as i64)
                }
                Param::Number(number) => SqlValue::Real(number),
                // Lua strings are bytes: what is not UTF-8 is a blob, and reads back as the same string
                Param::Text(Bytes(bytes)) => match String::from_utf8(bytes) {
                    Ok(text) => SqlValue::Text(text),
                    Err(not_text) => SqlValue::Blob(not_text.into_bytes()),
                },
            }
        }
    }

    fn column_names(stmt: &sqlite::Statement<'_>) -> Vec<Arc<str>> {
        (0..stmt.column_count())
            .map(|index| Arc::from(stmt.column_name(index).unwrap_or("")))
            .collect()
    }

    fn read_row(row: &sqlite::Row<'_>, names: &[Arc<str>]) -> sqlite::Result<Row> {
        let mut out = Vec::with_capacity(names.len());
        for (index, name) in names.iter().enumerate() {
            let cell = match row.get_ref(index)? {
                ValueRef::Null => continue,
                // a Lua number is a double: an INTEGER past 2^53 loses its low bits
                #[allow(clippy::cast_precision_loss)]
                ValueRef::Integer(number) => Cell::Number(number as f64),
                ValueRef::Real(number) => Cell::Number(number),
                ValueRef::Text(text) => Cell::Text(Bytes(
                    String::from_utf8_lossy(text).into_owned().into_bytes(),
                )),
                ValueRef::Blob(bytes) => Cell::Text(Bytes(bytes.to_vec())),
            };
            out.push((Arc::clone(name), cell));
        }
        Ok(Row(out))
    }

    /// An open SQLite database: one connection.
    #[derive(Clone, Object)]
    pub struct Database {
        /// Shared with the statements `prepare` makes; the connection inside is gone once `close` ran.
        conn: Arc<SharedConn>,
    }

    /// Open a SQLite database file, creating it when it does not exist. `":memory:"` is a database in memory,
    /// gone when it is closed; a `file:` URI is read as one.
    ///
    /// ```luau
    /// local db = assert(rusqlite.open(":memory:"))
    /// assert(db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)"))
    /// assert(db:execute("INSERT INTO t (v) VALUES (?)", "hello") == 1)
    /// local row = assert(db:query_one("SELECT id, v FROM t WHERE v = ?", "hello"))
    /// assert(row.id == 1 and row.v == "hello")
    /// db:close()
    /// local missing, err = rusqlite.open("/no/such/folder/x.db")
    /// assert(missing == nil and err ~= nil and err.kind == "cannot_open")
    /// ```
    pub fn open(path: String) -> Result<Database, OpenError> {
        // OPEN_NO_MUTEX: `SharedConn` serialises access, SQLite's own per-connection mutex would be the same
        // work twice.
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI;
        match sqlite::Connection::open_with_flags(&path, flags) {
            Ok(conn) => Ok(Database {
                conn: Arc::new(SharedConn(Mutex::new(Some(conn)))),
            }),
            Err(error) => Err(OpenError::CannotOpen {
                path,
                reason: error.to_string(),
            }),
        }
    }

    #[mlua_ir::object]
    impl Database {
        /// Run one statement; how many rows it changed (0 for a statement that changes none, such as
        /// `CREATE TABLE`).
        ///
        /// ```luau
        /// local db = assert(rusqlite.open(":memory:"))
        /// assert(db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)") == 0)
        /// assert(db:execute("INSERT INTO t (v) VALUES (?)", "a") == 1)
        /// local n, err = db:execute("NOT VALID SQL")
        /// assert(n == nil and err ~= nil and err.kind == "sql")
        /// ```
        pub fn execute(&self, sql: String, params: Variadic<Option<Param>>) -> Result<u64, Error> {
            self.conn.execute(&sql, params.0)
        }

        /// Run one SELECT; every row, in order.
        ///
        /// ```luau
        /// local db = assert(rusqlite.open(":memory:"))
        /// assert(db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)"))
        /// assert(db:execute("INSERT INTO t (v) VALUES (?)", "a") == 1)
        /// assert(db:execute("INSERT INTO t (v) VALUES (?)", "b") == 1)
        /// local rows = assert(db:query("SELECT id, v FROM t ORDER BY id"))
        /// assert(#rows == 2 and rows[1].v == "a" and rows[2].id == 2)
        /// ```
        pub fn query(
            &self,
            sql: String,
            params: Variadic<Option<Param>>,
        ) -> Result<Vec<Row>, Error> {
            self.conn.query(&sql, params.0)
        }

        /// Run one SELECT; its first row, or `nil` when it has none.
        ///
        /// ```luau
        /// local db = assert(rusqlite.open(":memory:"))
        /// assert(db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)"))
        /// assert(db:execute("INSERT INTO t (v) VALUES (?)", "a") == 1)
        /// local row = assert(db:query_one("SELECT v FROM t WHERE id = ?", 1))
        /// assert(row.v == "a")
        /// assert(db:query_one("SELECT v FROM t WHERE id = ?", 99) == nil)
        /// ```
        pub fn query_one(
            &self,
            sql: String,
            params: Variadic<Option<Param>>,
        ) -> Result<Option<Row>, Error> {
            self.conn.query_one(&sql, params.0)
        }

        /// A statement to run many times on this database's connection. The SQL is not checked here: a mistake
        /// in it is the error of the statement's first call.
        ///
        /// ```luau
        /// local db = assert(rusqlite.open(":memory:"))
        /// assert(db:execute("CREATE TABLE t (v TEXT)"))
        /// local insert = db:prepare("INSERT INTO t (v) VALUES (?)")
        /// assert(insert:execute("a") == 1)
        /// assert(insert:execute("b") == 1)
        /// ```
        pub fn prepare(&self, sql: String) -> Statement {
            Statement {
                sql: Arc::from(sql),
                conn: self.conn.clone(),
            }
        }

        /// Close the connection. Later calls on this database and on its statements fail with `closed`; closing
        /// again does nothing.
        ///
        /// ```luau
        /// local db = assert(rusqlite.open(":memory:"))
        /// local select = db:prepare("SELECT 1 AS one")
        /// db:close()
        /// db:close()
        /// local rows, err = db:query("SELECT 1")
        /// assert(rows == nil and err ~= nil and err.kind == "closed")
        /// local _, statement_err = select:query()
        /// assert(statement_err ~= nil and statement_err.kind == "closed")
        /// ```
        pub fn close(&self) {
            self.conn.close();
        }
    }

    /// SQL kept for many calls, made by `db:prepare(sql)`. It runs on the database's connection.
    #[derive(Clone, Object)]
    pub struct Statement {
        sql: Arc<str>,
        conn: Arc<SharedConn>,
    }

    #[mlua_ir::object]
    impl Statement {
        /// Run the statement; how many rows it changed.
        ///
        /// ```luau
        /// local db = assert(rusqlite.open(":memory:"))
        /// assert(db:execute("CREATE TABLE t (v TEXT)"))
        /// local insert = db:prepare("INSERT INTO t (v) VALUES (?)")
        /// assert(insert:execute("a") == 1)
        /// local n, err = insert:execute()
        /// assert(n == nil and err ~= nil and err.kind == "parameter_count")
        /// ```
        pub fn execute(&self, params: Variadic<Option<Param>>) -> Result<u64, Error> {
            self.conn.execute(&self.sql, params.0)
        }

        /// Run the SELECT; every row, in order.
        ///
        /// ```luau
        /// local db = assert(rusqlite.open(":memory:"))
        /// assert(db:execute("CREATE TABLE t (v TEXT)"))
        /// assert(db:execute("INSERT INTO t (v) VALUES (?)", "a") == 1)
        /// local select = db:prepare("SELECT v FROM t WHERE v = ?")
        /// local rows = assert(select:query("a"))
        /// assert(#rows == 1 and rows[1].v == "a")
        /// ```
        pub fn query(&self, params: Variadic<Option<Param>>) -> Result<Vec<Row>, Error> {
            self.conn.query(&self.sql, params.0)
        }

        /// Run the SELECT; its first row, or `nil` when it has none.
        ///
        /// ```luau
        /// local db = assert(rusqlite.open(":memory:"))
        /// assert(db:execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)"))
        /// assert(db:execute("INSERT INTO t (v) VALUES (?)", "a") == 1)
        /// local select = db:prepare("SELECT v FROM t WHERE id = ?")
        /// assert(assert(select:query_one(1)).v == "a")
        /// assert(select:query_one(99) == nil)
        /// ```
        pub fn query_one(&self, params: Variadic<Option<Param>>) -> Result<Option<Row>, Error> {
            self.conn.query_one(&self.sql, params.0)
        }
    }
}

neoc_module::module!(rusqlite, api);

#[cfg(all(test, not(feature = "module")))]
#[path = "lib_tests.rs"]
mod tests;
