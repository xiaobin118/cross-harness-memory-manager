-- This database belongs to the collector, never attached to the central DB.
CREATE TABLE streams (
    root_id TEXT PRIMARY KEY,
    collector_id TEXT NOT NULL UNIQUE,
    seq INTEGER NOT NULL DEFAULT 0,
    dirty INTEGER NOT NULL DEFAULT 0,
    gap INTEGER NOT NULL DEFAULT 0,
    scanned INTEGER NOT NULL DEFAULT 0
) STRICT;

-- A position is local insertion order, not a clock or canonical version.
-- Per-stream seq is contiguous. The previous sequence is the dependency.
CREATE TABLE outbox (
    position INTEGER PRIMARY KEY,
    collector_id TEXT NOT NULL REFERENCES streams(collector_id),
    seq INTEGER NOT NULL CHECK(seq>0),
    event_id TEXT NOT NULL UNIQUE,
    root_id TEXT NOT NULL REFERENCES streams(root_id),
    source_id TEXT NOT NULL,
    sample TEXT NOT NULL CHECK(json_valid(sample)),
    observed_at INTEGER NOT NULL DEFAULT (unixepoch()),
    acknowledged INTEGER NOT NULL DEFAULT 0 CHECK(acknowledged IN (0,1)),
    echo_plan TEXT,
    UNIQUE(collector_id,seq)
) STRICT;
CREATE INDEX unsent_in_order ON outbox(position) WHERE acknowledged=0;
CREATE INDEX source_history ON outbox(source_id,position);

-- Last readable reference survives disappearance and decoding failures.
CREATE TABLE inventory (
    source_id TEXT PRIMARY KEY,
    root_id TEXT NOT NULL REFERENCES streams(root_id),
    sample TEXT NOT NULL CHECK(json_valid(sample)),
    last_body TEXT CHECK(json_valid(last_body))
) STRICT;
CREATE INDEX inventory_by_root ON inventory(root_id);

-- A central decision can make an ordinary endpoint sensitive even when
-- its own bytes have not changed. These opaque labels are monotonic.
CREATE TABLE sealed_sources(source_id TEXT PRIMARY KEY) STRICT;
