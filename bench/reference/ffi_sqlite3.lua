-- The bench's reference for rusqlite: SQLite called from LuaJIT through its FFI, with no binding library in between.
-- This is NOT a published library. OpenResty ships no SQLite binding, so the reference is written here: the smallest
-- LuaJIT code that gives the module's calls (open, execute, query, query_one, prepare, close) over the libsqlite3 the
-- kit image ships (Debian's, loaded dynamically; the module under neoc has its own bundled one, a different build).
-- It does what the module does for the bench's values: statements are cached by their SQL (rusqlite's
-- `prepare_cached`), a boolean binds as 0 or 1, a whole number as INTEGER, any other number as REAL, a string as TEXT
-- (the module binds a string that is not UTF-8 as BLOB; the bench binds only ASCII), nil as NULL, a row is a table
-- from column name to value with NULL absent, INTEGER and REAL are numbers and TEXT is a string. It raises on a
-- failure (the module returns nil and an error): the bench only runs calls that succeed.
local ffi = require("ffi")

ffi.cdef([[
typedef struct sqlite3 sqlite3;
typedef struct sqlite3_stmt sqlite3_stmt;
int sqlite3_open_v2(const char *filename, sqlite3 **db, int flags, const char *vfs);
int sqlite3_close_v2(sqlite3 *db);
const char *sqlite3_errmsg(sqlite3 *db);
int sqlite3_prepare_v2(sqlite3 *db, const char *sql, int nbytes, sqlite3_stmt **stmt, const char **tail);
int sqlite3_finalize(sqlite3_stmt *stmt);
int sqlite3_reset(sqlite3_stmt *stmt);
int sqlite3_clear_bindings(sqlite3_stmt *stmt);
int sqlite3_step(sqlite3_stmt *stmt);
int sqlite3_changes(sqlite3 *db);
int sqlite3_bind_parameter_count(sqlite3_stmt *stmt);
int sqlite3_bind_null(sqlite3_stmt *stmt, int index);
int sqlite3_bind_int64(sqlite3_stmt *stmt, int index, int64_t value);
int sqlite3_bind_double(sqlite3_stmt *stmt, int index, double value);
int sqlite3_bind_text(sqlite3_stmt *stmt, int index, const char *text, int nbytes, void (*destructor)(void *));
int sqlite3_column_count(sqlite3_stmt *stmt);
const char *sqlite3_column_name(sqlite3_stmt *stmt, int column);
int sqlite3_column_type(sqlite3_stmt *stmt, int column);
int64_t sqlite3_column_int64(sqlite3_stmt *stmt, int column);
double sqlite3_column_double(sqlite3_stmt *stmt, int column);
const unsigned char *sqlite3_column_text(sqlite3_stmt *stmt, int column);
int sqlite3_column_bytes(sqlite3_stmt *stmt, int column);
]])

local lib = ffi.load("libsqlite3.so.0")

local OK, ROW, DONE = 0, 100, 101
local OPEN_READWRITE, OPEN_CREATE, OPEN_NOMUTEX, OPEN_URI = 0x2, 0x4, 0x8000, 0x40
local INTEGER, FLOAT, TEXT, BLOB, NULL = 1, 2, 3, 4, 5
local TRANSIENT = ffi.cast("void (*)(void *)", -1) -- SQLITE_TRANSIENT: SQLite copies the text

local Database = {}
Database.__index = Database
local Statement = {}
Statement.__index = Statement

local function fail(db, what)
    error(what .. ": " .. ffi.string(lib.sqlite3_errmsg(db)), 3)
end

local function open(path)
    local out = ffi.new("sqlite3*[1]")
    local flags = OPEN_READWRITE + OPEN_CREATE + OPEN_NOMUTEX + OPEN_URI
    if lib.sqlite3_open_v2(path, out, flags, nil) ~= OK then
        fail(out[0], "cannot open " .. path)
    end
    return setmetatable({ handle = out[0], cache = {} }, Database)
end

-- The prepared statement for `sql`, parsed once (rusqlite's prepare_cached).
function Database:statement(sql)
    local stmt = self.cache[sql]
    if stmt == nil then
        local out = ffi.new("sqlite3_stmt*[1]")
        if lib.sqlite3_prepare_v2(self.handle, sql, #sql, out, nil) ~= OK then
            fail(self.handle, "prepare")
        end
        stmt = out[0]
        self.cache[sql] = stmt
    end
    return stmt
end

local function bind(db, stmt, count, ...)
    local expected = lib.sqlite3_bind_parameter_count(stmt)
    if count ~= expected then
        error(count .. " values were given, the statement has " .. expected .. " placeholders", 3)
    end
    for index = 1, count do
        local value = select(index, ...)
        local kind = type(value)
        local code
        if value == nil then
            code = lib.sqlite3_bind_null(stmt, index)
        elseif kind == "boolean" then
            code = lib.sqlite3_bind_int64(stmt, index, value and 1 or 0)
        elseif kind == "number" then
            if value % 1 == 0 and value >= -2 ^ 63 and value < 2 ^ 63 then
                code = lib.sqlite3_bind_int64(stmt, index, value)
            else
                code = lib.sqlite3_bind_double(stmt, index, value)
            end
        else
            code = lib.sqlite3_bind_text(stmt, index, value, #value, TRANSIENT)
        end
        if code ~= OK then
            fail(db, "bind")
        end
    end
end

local function column(stmt, index)
    local kind = lib.sqlite3_column_type(stmt, index)
    if kind == INTEGER then
        return tonumber(lib.sqlite3_column_int64(stmt, index))
    elseif kind == FLOAT then
        return lib.sqlite3_column_double(stmt, index)
    elseif kind == TEXT or kind == BLOB then
        return ffi.string(lib.sqlite3_column_text(stmt, index), lib.sqlite3_column_bytes(stmt, index))
    end
    return nil -- NULL: absent from the row
end

local function read_row(stmt, names, count)
    local row = {}
    for index = 0, count - 1 do
        row[names[index + 1]] = column(stmt, index)
    end
    return row
end

local function names_of(stmt, count)
    local names = {}
    for index = 0, count - 1 do
        names[index + 1] = ffi.string(lib.sqlite3_column_name(stmt, index))
    end
    return names
end

-- Binds and runs `sql`; `collect(stmt)` reads what the rows hold, then the statement is reset for the next call.
local function run(db, sql, count, collect, ...)
    local stmt = db:statement(sql)
    bind(db.handle, stmt, count, ...)
    local ok, result = pcall(collect, db, stmt)
    lib.sqlite3_reset(stmt)
    lib.sqlite3_clear_bindings(stmt)
    if not ok then
        error(result, 0)
    end
    return result
end

local function changed(db, stmt)
    local code = lib.sqlite3_step(stmt)
    if code ~= DONE then
        fail(db.handle, "execute")
    end
    return lib.sqlite3_changes(db.handle)
end

local function every(db, stmt)
    local count = lib.sqlite3_column_count(stmt)
    local names = names_of(stmt, count)
    local rows = {}
    while true do
        local code = lib.sqlite3_step(stmt)
        if code == DONE then
            return rows
        elseif code ~= ROW then
            fail(db.handle, "query")
        end
        rows[#rows + 1] = read_row(stmt, names, count)
    end
end

local function first(db, stmt)
    local count = lib.sqlite3_column_count(stmt)
    local code = lib.sqlite3_step(stmt)
    if code == ROW then
        return read_row(stmt, names_of(stmt, count), count)
    elseif code ~= DONE then
        fail(db.handle, "query")
    end
    return nil
end

function Database:execute(sql, ...)
    return run(self, sql, select("#", ...), changed, ...)
end

function Database:query(sql, ...)
    return run(self, sql, select("#", ...), every, ...)
end

function Database:query_one(sql, ...)
    return run(self, sql, select("#", ...), first, ...)
end

function Database:prepare(sql)
    return setmetatable({ db = self, sql = sql }, Statement)
end

function Database:close()
    for _, stmt in pairs(self.cache) do
        lib.sqlite3_finalize(stmt)
    end
    self.cache = {}
    lib.sqlite3_close_v2(self.handle)
end

function Statement:execute(...)
    return self.db:execute(self.sql, ...)
end

function Statement:query(...)
    return self.db:query(self.sql, ...)
end

function Statement:query_one(...)
    return self.db:query_one(self.sql, ...)
end

return { open = open }
