-- The workloads rusqlite is measured with, defined once. Plain Lua that runs unchanged under neoc (Luau) and
-- OpenResty's LuaJIT: bench.lua times these operations against the FFI reference in reference/ffi_sqlite3.lua,
-- benches/units.rs counts the instructions of the same calls, and the spec uses the same table and rows.
local workloads = {}

-- One table: an integer key, text, a real, and a text that is NULL on every fifth row.
workloads.schema = "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL, score REAL, tag TEXT)"

-- The row of an id: id, name, score and tag (nil on every fifth row).
function workloads.row(id)
    local tag = nil
    if id % 5 ~= 0 then
        tag = "tag-" .. (id % 7)
    end
    return id, "item-" .. id, id * 0.25, tag
end

workloads.insert = "INSERT OR REPLACE INTO items (id, name, score, tag) VALUES (?, ?, ?, ?)"
workloads.select = "SELECT id, name, score, tag FROM items WHERE id <= ? ORDER BY id"
workloads.select_one = "SELECT id, name, score, tag FROM items WHERE id = ?"
workloads.update = "UPDATE items SET score = ? WHERE id = ?"

-- How many rows the table holds, and how many the small and large queries read.
workloads.rows = 10000
workloads.sizes = { small = 100, large = 10000 }
-- A batch of inserts (ids past the table's, replaced on every run): how many.
workloads.batch = 1000
workloads.batch_first = 20001

-- Fill a database through the calls both sides share. `db` has execute and prepare.
function workloads.populate(db)
    assert(db:execute(workloads.schema))
    assert(db:execute("BEGIN"))
    local insert = db:prepare(workloads.insert)
    for id = 1, workloads.rows do
        assert(insert:execute(workloads.row(id)))
    end
    assert(db:execute("COMMIT"))
end

-- What a result must agree on across runtimes: the rows' count and their sums, so that a wrong value shows.
function workloads.summary(rows)
    if rows == nil then
        return "none"
    end
    if rows.id ~= nil then
        rows = { rows }
    end
    local ids, scores, names, tags = 0, 0, 0, 0
    for _, row in ipairs(rows) do
        ids = ids + row.id
        scores = scores + row.score
        names = names + #row.name
        if row.tag ~= nil then
            tags = tags + #row.tag
        end
    end
    return { count = #rows, ids = ids, scores = scores, names = names, tags = tags }
end

return workloads
