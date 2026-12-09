-- rusqlite's operations for the kit's bench: this module under neoc, and the same calls over libsqlite3 through
-- LuaJIT's FFI (reference/ffi_sqlite3.lua; see its header for what that is and is not). Both sides have
-- open(path) and a database with execute, query, query_one and prepare, over an in-memory database that holds the
-- rows of workloads.lua, so the same calls run on both sides.
local harness = require("harness")
local workloads = require("workloads")
local sqlite
if jit then
    sqlite = require("ffi_sqlite3")
else
    sqlite = require("rusqlite")
end
local unpack = table.unpack or unpack

local db = assert(sqlite.open(":memory:"))
workloads.populate(db)

local select_one = db:prepare(workloads.select_one)
local update = db:prepare(workloads.update)
local insert = db:prepare(workloads.insert)

local function query(limit)
    return assert(db:query(workloads.select, limit))
end

local function rows_of(id, count)
    local out = {}
    for i = id, id + count - 1 do
        out[#out + 1] = { workloads.row(i) }
    end
    return out
end
local batch = rows_of(workloads.batch_first, workloads.batch)
local function insert_batch()
    assert(db:execute("BEGIN"))
    for i = 1, #batch do
        assert(insert:execute(unpack(batch[i], 1, 4)))
    end
    assert(db:execute("COMMIT"))
    return #batch
end

local operations = {
    { name = "query_small", fn = query, input = workloads.sizes.small, check = workloads.summary },
    { name = "query_large", fn = query, input = workloads.sizes.large, check = workloads.summary },
    {
        name = "query_one",
        fn = function(id)
            return assert(db:query_one(workloads.select_one, id))
        end,
        input = 5000,
        check = workloads.summary,
    },
    {
        name = "prepared_query_one",
        fn = function(id)
            return assert(select_one:query_one(id))
        end,
        input = 5000,
        check = workloads.summary,
    },
    {
        name = "update",
        fn = function(id)
            return assert(update:execute(7.5, id))
        end,
        input = 5000,
    },
    { name = "insert_batch", fn = insert_batch },
}
harness.run(operations)
db:close()
