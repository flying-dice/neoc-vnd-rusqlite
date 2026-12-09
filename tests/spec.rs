//! The executable spec: the Gherkin features in `features/`, plus the standard ones neoc-module-spec ships (require,
//! types, performance), run against the built module as a black box by the neoc module kit (`neoc-kit spec`).
//!
//! A scenario's databases are `:memory:` or files in this run's own scratch folder (`neoc_module_spec::scratch`);
//! nothing else on the machine is opened. Each scenario is one Luau script: the Given steps write its setup, the When
//! step its call, and the Then steps judge what that call returns.

use std::sync::atomic::{AtomicUsize, Ordering};

use cucumber::{given, then, when};
use neoc_module_spec::{Spec, luau_text, run_script, scratch};

/// The setup a scenario's Given steps have written, in order, as Luau statements.
#[derive(Default)]
struct Scenario {
    setup: Vec<String>,
}

fn add_setup(world: &mut Spec, statement: String) {
    world.state::<Scenario>().setup.push(statement);
}

/// The scenario's call: its setup, then `expression`, as one expression returning what `expression` returns.
fn call(world: &mut Spec, expression: String) {
    let setup = world.state::<Scenario>().setup.join("\n");
    world.call = Some(format!("(function()\n{setup}\nreturn {expression}\nend)()"));
}

/// ", <values>" for a step that gives values, nothing for one that gives none.
fn values(values: &str) -> String {
    format!(", {values}")
}

// ---------------------------------------------------------------- databases

#[given("an open in-memory database")]
fn memory(world: &mut Spec) {
    add_setup(world, "local db = assert(rusqlite.open(':memory:'))".into());
}

/// A path in this run's scratch folder: unique for every scenario, so that a scenario's file is its own.
fn scratch_path(name: &str) -> String {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let folder = scratch("databases").join(format!("db{}", COUNT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&folder).expect("the scenario's folder can be made");
    folder.join(name).to_string_lossy().into_owned()
}

#[given(regex = r"^a database file named (\S+) in a temporary folder$")]
fn file(world: &mut Spec, name: String) {
    let path = scratch_path(&name);
    add_setup(
        world,
        format!(
            "local path = {}\nlocal db = assert(rusqlite.open(path))",
            luau_text(&path)
        ),
    );
}

#[given(regex = r"^a database in a temporary folder that does not exist$")]
fn missing_folder(world: &mut Spec) {
    let path = std::path::Path::new(&scratch_path("a.db"))
        .parent()
        .expect("the file has a folder")
        .join("not-made")
        .join("x.db");
    add_setup(
        world,
        format!("local path = {}", luau_text(&path.to_string_lossy())),
    );
}

#[given("a second connection to the same file that does not wait for a lock")]
fn second_connection(world: &mut Spec) {
    add_setup(
        world,
        "local other = assert(rusqlite.open(path))
assert(other:query('PRAGMA busy_timeout = 0'))"
            .into(),
    );
}

#[given("the database is closed")]
fn closed(world: &mut Spec) {
    add_setup(world, "db:close()".into());
}

#[given("the database is opened again")]
fn reopened(world: &mut Spec) {
    add_setup(world, "db = assert(rusqlite.open(path))".into());
}

#[given(regex = r#"^I ran "([^"]+)"$"#)]
fn ran(world: &mut Spec, sql: String) {
    add_setup(world, format!("assert(db:execute({}))", luau_text(&sql)));
}

#[given(regex = r#"^I tried "([^"]+)"$"#)]
fn tried(world: &mut Spec, sql: String) {
    add_setup(world, format!("db:execute({})", luau_text(&sql)));
}

#[given(regex = r#"^I ran "([^"]+)" with (.+)$"#)]
fn ran_with(world: &mut Spec, sql: String, with: String) {
    add_setup(
        world,
        format!("assert(db:execute({}{}))", luau_text(&sql), values(&with)),
    );
}

#[given(regex = r"^a table numbers holding the whole numbers 1 to (\d+) and their labels$")]
fn numbers(world: &mut Spec, count: u64) {
    add_setup(
        world,
        "assert(db:execute('CREATE TABLE numbers (n INTEGER PRIMARY KEY, label TEXT)'))".into(),
    );
    add_setup(
        world,
        format!(
            "assert(db:execute([==[WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < ?) \
             INSERT INTO numbers SELECT n, 'row-' || n FROM c]==], {count}))"
        ),
    );
}

#[given(regex = r#"^a statement "([^"]+)"$"#)]
fn statement(world: &mut Spec, sql: String) {
    add_setup(
        world,
        format!("local stmt = db:prepare({})", luau_text(&sql)),
    );
}

// ---------------------------------------------------------------- calls

#[when(regex = r"^I open the database$")]
fn open_database(world: &mut Spec) {
    call(world, "rusqlite.open(path)".into());
}

#[when(regex = r"^I open the path (.+)$")]
fn open_path(world: &mut Spec, path: String) {
    call(world, format!("rusqlite.open({})", luau_text(&path)));
}

#[when(regex = r#"^I execute "([^"]*)"$"#)]
fn execute(world: &mut Spec, sql: String) {
    call(world, format!("db:execute({})", luau_text(&sql)));
}

#[when(regex = r#"^I execute "([^"]*)" with (.+)$"#)]
fn execute_with(world: &mut Spec, sql: String, with: String) {
    call(
        world,
        format!("db:execute({}{})", luau_text(&sql), values(&with)),
    );
}

#[when(regex = r#"^I query "([^"]+)"$"#)]
fn query(world: &mut Spec, sql: String) {
    call(world, format!("db:query({})", luau_text(&sql)));
}

#[when(regex = r#"^I query "([^"]+)" with (.+)$"#)]
fn query_with(world: &mut Spec, sql: String, with: String) {
    call(
        world,
        format!("db:query({}{})", luau_text(&sql), values(&with)),
    );
}

#[when(regex = r#"^I query one "([^"]+)"$"#)]
fn query_one(world: &mut Spec, sql: String) {
    call(world, format!("db:query_one({})", luau_text(&sql)));
}

#[when(regex = r#"^I query one "([^"]+)" with (.+)$"#)]
fn query_one_with(world: &mut Spec, sql: String, with: String) {
    call(
        world,
        format!("db:query_one({}{})", luau_text(&sql), values(&with)),
    );
}

#[when(regex = r#"^the second connection executes "([^"]+)"$"#)]
fn other_execute(world: &mut Spec, sql: String) {
    call(world, format!("other:execute({})", luau_text(&sql)));
}

#[when("I execute the statement")]
fn statement_execute(world: &mut Spec) {
    call(world, "stmt:execute()".into());
}

#[when(regex = r"^I execute the statement with (.+)$")]
fn statement_execute_with(world: &mut Spec, with: String) {
    call(world, format!("stmt:execute({with})"));
}

#[when("I query the statement")]
fn statement_query(world: &mut Spec) {
    call(world, "stmt:query()".into());
}

#[when(regex = r"^I query the statement with (.+)$")]
fn statement_query_with(world: &mut Spec, with: String) {
    call(world, format!("stmt:query({with})"));
}

#[when("I query one of the statement")]
fn statement_query_one(world: &mut Spec) {
    call(world, "stmt:query_one()".into());
}

#[when(regex = r"^I query one of the statement with (.+)$")]
fn statement_query_one_with(world: &mut Spec, with: String) {
    call(world, format!("stmt:query_one({with})"));
}

#[when(regex = r"^I execute the statement once for each of (.+)$")]
fn statement_each(world: &mut Spec, each: String) {
    // the statement runs once per value, and the call returns how many rows all the runs changed
    call(
        world,
        format!(
            "(function() local total = 0 for _, v in ipairs({{ {each} }}) do total += assert(stmt:execute(v)) end \
             return total end)()"
        ),
    );
}

#[when("I close the database twice and use it")]
fn close_twice(world: &mut Spec) {
    call(
        world,
        "(function() db:close() db:close() return db:query('SELECT 1') end)()".into(),
    );
}

#[when(regex = r"^I store a string of (\d+) MB and read it back$")]
fn big_string(world: &mut Spec, megabytes: usize) {
    call(
        world,
        format!(
            "(function() assert(db:execute('CREATE TABLE big (v TEXT)')) \
             local s = string.rep('x', {megabytes} * 1048576) \
             assert(db:execute('INSERT INTO big VALUES (?)', s)) \
             return assert(db:query_one('SELECT v FROM big')).v == s end)()"
        ),
    );
}

#[when(regex = r"^I count the rows of numbers read by one query$")]
fn count_rows(world: &mut Spec) {
    call(
        world,
        "#assert(db:query('SELECT n, label FROM numbers ORDER BY n'))".into(),
    );
}

// ---------------------------------------------------------------- results

/// The last line of the script that makes the call and prints `what` of the error it returns.
fn error_line(world: &mut Spec, what: &str) -> (String, String) {
    let call = world.call.clone().expect("a When step sets the call");
    let script = format!(
        "local rusqlite = require('rusqlite')\n\
         local ok, value, err = pcall(function() return {call} end)\n\
         if not ok then print('raised\\t' .. (string.gsub(tostring(value), '%s+', ' '))) return end\n\
         if value ~= nil then print('value\\t' .. tostring(value)) return end\n\
         print('error\\t' .. tostring(err.{what}))\n"
    );
    let output = run_script(&script);
    assert!(
        output.status.success(),
        "neoc failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().last().unwrap_or_default();
    let (kind, detail) = line.split_once('\t').unwrap_or((line, ""));
    (kind.to_owned(), detail.to_owned())
}

#[then(regex = r#"^the error kind is "(\w+)"$"#)]
fn error_kind(world: &mut Spec, kind: String) {
    assert_eq!(error_line(world, "kind"), ("error".into(), kind));
}

#[then(regex = r#"^the error field (\w+) is (.+)$"#)]
fn error_field(world: &mut Spec, field: String, expected: String) {
    let (kind, detail) = error_line(world, &field);
    assert_eq!(kind, "error", "the call returned no error: {detail}");
    assert_eq!(detail, expected.trim_matches('"'));
}

#[then(regex = r#"^the error op is "([^"]+)"$"#)]
fn error_op(world: &mut Spec, op: String) {
    assert_eq!(error_line(world, "op"), ("error".into(), op));
}

#[then("I get a database")]
fn a_database(world: &mut Spec) {
    let outcome =
        world.outcome(r#"print("db	" .. type(value) .. " " .. tostring(value.execute ~= nil))"#);
    assert_eq!(
        (outcome.kind.as_str(), outcome.detail.as_str()),
        ("db", "userdata true"),
        "expected a database"
    );
}

#[then("I get no row and no error")]
fn no_row(world: &mut Spec) {
    let outcome = world.outcome(r#"print("value	" .. show(value))"#);
    assert_eq!(
        (outcome.kind.as_str(), outcome.detail.as_str()),
        ("nil", "nil"),
        "expected nil with no error"
    );
}

fn main() {
    neoc_module_spec::run(env!("CARGO_MANIFEST_DIR"));
}
