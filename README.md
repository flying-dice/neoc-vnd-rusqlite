# rusqlite for neoc

[![Live CI status](https://github.com/flying-dice/neoc-vnd-rusqlite/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/flying-dice/neoc-vnd-rusqlite/actions/workflows/ci.yml)

<a href="https://github.com/flying-dice/neoc-vnd-rusqlite/actions/workflows/ci.yml">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/flying-dice/neoc-vnd-rusqlite/metrics/dashboard.dark.svg">
    <img alt="Module health dashboard: feature coverage, unit coverage and benchmark history from CI. See CI for details." src="https://raw.githubusercontent.com/flying-dice/neoc-vnd-rusqlite/metrics/dashboard.light.svg" width="420">
  </picture>
</a>

Feature coverage measures Rust source lines executed through the Gherkin `.feature` files; unit coverage measures the
same source lines independently through Rust unit tests. Performance shows this module's own measured timings per Linux
architecture. This repository serves the dashboard from its dedicated `metrics` branch, rendered by the pinned NeoC
metrics reporter from the actual hosted CI snapshots. The shared native-module CI workflow updates it after each push or
manual run on `main`; a measurement that CI could not collect is shown as unavailable. The CI badge above is live. No
coverage or timing figure is recorded in this README.

SQLite for [NeoC](https://github.com/flying-dice/neoc), over the [rusqlite](https://crates.io/crates/rusqlite) crate with
its own bundled libsqlite3 (no system SQLite is needed or used). It is a native module: a shared library (`.so`, `.dylib`
on macOS) that neoc loads through a Luau alias and that you grant by its library name, `rusqlite`.

```luau
local rusqlite = require("@rusqlite")
local db = assert(rusqlite.open(":memory:"))
db:execute("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)")
assert(db:execute("INSERT INTO users (name) VALUES (?)", "alice") == 1)
local rows = assert(db:query("SELECT id, name FROM users"))   -- rows[1].id == 1, rows[1].name == "alice"
local row = db:query_one("SELECT * FROM users WHERE id = ?", 1)

-- For hot paths, prepare once and reuse:
local insert = db:prepare("INSERT INTO users (name) VALUES (?)")
insert:execute("alice")
insert:execute("bob")
db:close()
```

## API

- `rusqlite.open(path)` opens a database file, creating it when it does not exist. `":memory:"` is a database in memory
  and a `file:` URI is read as one. It returns a `Database`, or `nil, err` with `err.kind == "cannot_open"`.
- `db:execute(sql, ...)` runs one statement and returns how many rows it changed (0 for `CREATE TABLE`).
  `db:query(sql, ...)` returns every row of one SELECT, in order; `db:query_one(sql, ...)` returns its first row, or `nil`
  with no error when it has none.
- `db:prepare(sql)` returns a `Statement` with `execute(...)`, `query(...)` and `query_one(...)`, the same calls without
  the SQL. The SQL is not checked until the first call. A statement runs on the database's connection, so closing the
  database closes it for its statements too.
- `db:close()` drops the connection. Later calls on the database and its statements return `nil, err` with
  `err.kind == "closed"`; closing again does nothing.
- **One statement per call.** A second statement is the error `multiple_statements` (nothing runs) and SQL that is empty
  or only a comment is `empty_sql`. There is no `execute_batch`: run a script one statement per call.
- **Parameters** are the arguments after the SQL, bound to the placeholders in order. A `nil` binds `NULL`, the last one
  too. As many values as placeholders, or the error is `parameter_count` (with `given` and `expected`). A boolean binds as
  0 or 1, a whole number as INTEGER, any other number as REAL, a string as TEXT when it is UTF-8 and as BLOB otherwise.
  Anything else (a table, a function) is refused as an argument and the call raises.
- **Rows** are tables from column name to value. INTEGER and REAL come back as numbers (an INTEGER past 2^53 loses its
  low bits, as a Luau number cannot hold it), TEXT and BLOB as strings, and `NULL` as `nil`: the key is absent. Two
  columns of one name keep the last.
- **Errors** are returned, not raised: `nil, err`. `err.kind` is one of `closed`, `multiple_statements`, `empty_sql`,
  `parameter_count`, `constraint` (with `code`, SQLite's extended result code, 2067 for UNIQUE), `busy`, `sql` (with
  `code`) and `other` (such as `execute` given a statement that returns rows); opening gives `cannot_open` with the `path`.
  Every error has `message` and `op`, which names the call: `rusqlite.Database:execute`, `rusqlite.Statement:query`, and
  so on. Only a wrong argument raises.
- **Blocking.** libsqlite3 is synchronous, and a native module of neoc v0.3.2 cannot use mlua's async, so every call
  blocks the calling coroutine until SQLite returns, as the module always did. A slow query, or a commit on a slow disk,
  holds the worker for as long as it runs. A database is one connection behind a mutex.

The luau-lsp declarations, [`types/rusqlite.d.luau`](types/rusqlite.d.luau), are generated from the API's Rust signatures
and doc comments and ship in the release archive.

## Moving from `vnd:rusqlite`

The module used to be the built-in `require("vnd:rusqlite")`, a crate in NeoC's workspace. Its Rust is ported as it was:
the same functions, parameters, row shape, statement handling and errors. What changes is how a script reaches it:

- Fetch the library ([below](#get-the-library)), alias it in `.luaurc` and write `require("@rusqlite")` instead of
  `require("vnd:rusqlite")`.
- Grant it by library name, `neoc run --allow rusqlite main.luau`. A native library has the process's full power.
- An error's `op` is `rusqlite.Database:execute` where it was `vnd:rusqlite.Database:execute`, so code that matches the
  text of an `op` changes the prefix; `kind` and the other fields are the same.
- Nothing else changes in the API. Before, the old module ran on neoc's embedded Luau; now the library runs in the
  neoc that loads it (neoc v0.3.2, ABI `neoc-module/1`).

## Get the library

Each release has one archive per machine, with a `.sha256` next to it. Nothing fetches it for you: Lute's `lute pkg
install` gets this repository's source, not the library. Download it once per machine, into a `native/` folder in your
project:

| machine | `t` | `e` |
|---|---|---|
| Linux x86-64 | `x86_64-unknown-linux-gnu` | `so` |
| Linux arm64 | `aarch64-unknown-linux-gnu` | `so` |
| macOS arm64 | `aarch64-apple-darwin` | `dylib` |
| macOS x86-64 | `x86_64-apple-darwin` | `dylib` |

```sh
v=<version> t=x86_64-unknown-linux-gnu e=so   # a released <version> (see the releases page), your machine's row
a=neoc-rusqlite-$v-$t.tar.gz
u=https://github.com/flying-dice/neoc-vnd-rusqlite/releases/download/v$v
curl -fsSLO "$u/$a" && curl -fsSLO "$u/$a.sha256" && shasum -a 256 -c "$a.sha256" &&
  mkdir -p native && tar xzf "$a" -C native "neoc-rusqlite.$e" "types/rusqlite.d.luau" &&
  mv "native/neoc-rusqlite.$e" "native/rusqlite.$e" && rm "$a" "$a.sha256"
```

Nothing is unpacked unless both downloads succeed and `shasum` prints `OK`. Alias the library in your project's
`.luaurc` (`{ "aliases": { "rusqlite": "./native/rusqlite" } }`), require it as `require("@rusqlite")`, and grant it by
its library name, in the project's `neoc.json` (`{ "allow": ["rusqlite"] }`) or on the command line:
`neoc run --allow rusqlite main.luau`. The older bare-name lookup (`require("rusqlite")` with `LUA_CPATH`) still works in
v0.3.2 but is deprecated and retired after it. Don't commit `native/`. Native modules aren't supported on Windows.
[NeoC's native-modules guide for v0.3.2](https://github.com/flying-dice/neoc/blob/v0.3.2/_docs/native-modules/neoc.md)
has the rest.

**What the grant means.** A native library has the process's full power: a script that holds `rusqlite` can do anything
the process can. This module opens only the database paths a script gives it (SQLite creates a file when the path does not
exist) and reads and writes nothing else, but it is not a sandbox. Give the grant only to the apps that need it, and trust
where the file came from (the `.sha256` checks the archive against its download, not its publisher).

**Typing in luau-lsp.** The archive's declarations declare `require("rusqlite")` only, so luau-lsp rejects
`require("@rusqlite")` with them as they are. Leave that file as it is and give luau-lsp a copy that also accepts the
alias, in place of it:

```sh
awk '{ print } $0 == "declare require: ((path: \"rusqlite\") -> rusqlite)" { printf "\t& ((path: \"@rusqlite\") -> rusqlite)\n" }' \
  native/types/rusqlite.d.luau > rusqlite.alias.d.luau
```

## Performance

The kit's bench ([`bench/bench.lua`](bench/bench.lua), [`bench/workloads.lua`](bench/workloads.lua)) times the module's
calls under neoc against SQLite called straight from LuaJIT's FFI, over an in-memory table of 10 000 rows: a query of 100
and of 10 000 rows, `query_one` by key (on the database and on a prepared statement), a one-row `UPDATE`, and 1 000
inserts through a prepared statement inside a transaction. CI fails an operation over 1.5x the reference's time and
warns over 1.1x.

**What the reference is.** It is not a published library. OpenResty ships no SQLite binding and Lute has none, so the
reference is [`bench/reference/ffi_sqlite3.lua`](bench/reference/ffi_sqlite3.lua): the smallest LuaJIT FFI code that gives
the module's calls over the kit image's libsqlite3 (Debian's, loaded dynamically; the module has its own bundled one, a
different build). It caches statements by SQL as the module does and does the same conversions for the values the bench
uses, which are ASCII text, numbers and `nil`; it does not implement the module's blob binding or typed errors. A faster
or slower result against it therefore says how much the module's binding layer (Luau conversion and rows as tables)
costs against an unadorned FFI wrapper, not how it compares with an established SQLite binding. A pinned third-party
LuaJIT binding would be a stronger reference. No timing is recorded here: the numbers are in CI's `bench.md` and the
dashboard above.

**Known gaps.** These are from the port's local runs (kit image, Docker on WSL2, a machine other work also used, so
timings moved between runs); CI is the record.

- *Performance.* In the last run `query_large` (1.59x) and `insert_batch` (1.93x) were over the 1.5x gate and
  `query_small` (1.30x) between 1.1x and 1.5x (a warning), while `query_one`, the prepared `query_one` and `update` were
  under 1x; an earlier, busier run had `query_small` at 1.8x to 2.0x. The reference is LuaJIT's trace compiler calling C
  through the FFI, and part of the gap is Luau's interpreter against it, not the module. Callgrind shows two module-side
  costs: building each row's table through mlua's stack API (`query_large`, spread over `lua_rawset`, `lua_xpush` and
  allocation), and `insert_batch` spending about a seventh of its instructions formatting error text, because mlua-ir's
  `OneOf` argument conversion (`Param`) tries its variants in order and formats the reason for each it refuses, so a
  string costs two refusals. Moving `Text` first in `Param` is the cheap change to try; it was not measured. Until the
  gate passes the bench job is red on those operations.
- *Coverage.* The unit tests cover 156 of `src/`'s 157 lines and the features 153 of 157 (`kit coverage-units`,
  `kit spec --coverage`). What is missing is one line on the `#[mlua_ir::module]` attribute (a `?` in the code it
  generates) and, for the features alone, `Row`'s `Shape` impl, which only the declarations' generation runs.

## Develop

Every check runs in the neoc module kit, the image of the NeoC version this module builds against, from the repository
root. It builds what it tests and writes reports to `bench/out/`:

```sh
kit() { docker run --rm -v "$PWD:/work" -v neoc-kit-cache:/cache ghcr.io/flying-dice/neoc-module-kit:0.3.2 "$@"; }
kit doctor --strict             # the pins and the DRY rules, as CI checks them; builds nothing
kit spec                        # bench against the reference, then every feature against the built library
kit spec --coverage --no-bench  # feature coverage of src/ lines, through the features alone
kit coverage-units              # unit coverage of src/ lines, through the unit tests alone
kit lint                        # rustfmt's default style and clippy -D warnings
kit units -- --save-baseline=before                      # instructions per call; then -- --baseline=before
```

`NEOC_REGENERATE=1 cargo test --no-default-features --lib` rewrites the declarations after an API change, and
`cargo fmt` formats in the style `lint` checks. The tests open only `:memory:` databases and files in temporary folders
they create. CI runs the same checks on Linux amd64 and arm64, and the spec on macOS for a NeoC release.

Two agent skills come with the repository (`git clone --recurse-submodules`, or `git submodule update --init` in a
clone), linked for Claude Code from `.claude/skills/`: [neoc-module-dev](.agents/skills/neoc-module-dev/SKILL.md), how to
change a module (the story first, baselines before, numbers after), and
[fd-build](.agents/skills/fd-build/SKILL.md), how to build, starting with the Gherkin in `features/` written from the user stories.

## Release

Set `version` in `Cargo.toml` to one not yet released (it starts at `0.1.0`; check the releases page and keep every
existing release and its assets as they are), then tag `v<version>`. `release.yml` builds Linux x86-64 and arm64 and macOS
arm64 and x86-64, checks each with NeoC v0.3.2's neoc, and attaches `neoc-rusqlite-<version>-<target>.tar.gz` and its
`.sha256` to the release on a tag. Running it by hand against `main` is a packaging rehearsal that publishes nothing.

## NeoC version

This module builds against NeoC v0.3.2. `neoc-module` and `neoc-module-spec` in `Cargo.toml`, the `native-module-ci.yml`
and `native-module-release.yml` refs with `neoc: 0.3.2`, and the kit `:0.3.2` all name that release (the kit refuses a
mix). To move to a newer NeoC, change all of them together, run `cargo update -p neoc-module -p neoc-module-spec`,
regenerate the declarations and run every check.

## Licence

MIT or Apache-2.0, at your option, as NeoC: [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE).
