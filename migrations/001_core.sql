-- Position orders whole decision batches. Observations can share a revision.
CREATE TABLE events (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id TEXT NOT NULL UNIQUE,
    schema_version INTEGER NOT NULL DEFAULT 1 CHECK (schema_version = 1),
    memory_id TEXT NOT NULL,
    scope TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    correlation_id TEXT NOT NULL,
    causation_id TEXT,
    collector_id TEXT,
    source_seq INTEGER CHECK (source_seq > 0),
    payload TEXT NOT NULL CHECK (json_valid(payload) AND json_array_length(payload) > 0),
    -- Verified ordinary text for offline FTS rebuilds. Sensitive revisions leave it NULL.
    index_text TEXT,
    observed_at INTEGER NOT NULL DEFAULT (unixepoch()),
    CHECK ((collector_id IS NULL) = (source_seq IS NULL)),
    UNIQUE (collector_id, source_seq)
) STRICT;

-- REPLACE can implicitly delete a row without firing a delete trigger when
-- another connection has recursive_triggers off. Guard all three unique keys.
CREATE TRIGGER events_no_replace BEFORE INSERT ON events
WHEN EXISTS (
    SELECT 1 FROM events
    WHERE event_id = NEW.event_id OR position = NEW.position
       OR (collector_id = NEW.collector_id AND source_seq = NEW.source_seq)
)
BEGIN
    SELECT RAISE(ABORT, 'event already exists');
END;

CREATE TRIGGER events_no_update BEFORE UPDATE ON events
BEGIN
    SELECT RAISE(ABORT, 'events are append-only');
END;

CREATE TRIGGER events_no_delete BEFORE DELETE ON events
BEGIN
    SELECT RAISE(ABORT, 'events are append-only');
END;

CREATE TABLE revisions (
    memory_id TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    scope TEXT NOT NULL,
    body TEXT NOT NULL CHECK (json_valid(body)),
    position INTEGER NOT NULL REFERENCES events(position),
    PRIMARY KEY (memory_id, version)
) STRICT;

CREATE TABLE consumer_cursors (
    collector_id TEXT PRIMARY KEY,
    seq INTEGER NOT NULL CHECK (seq > 0),
    position INTEGER NOT NULL REFERENCES events(position)
) STRICT;

CREATE TABLE conflicts (
    conflict_id TEXT PRIMARY KEY,
    memory_id TEXT NOT NULL,
    base TEXT NOT NULL CHECK (json_valid(base)),
    ours TEXT NOT NULL CHECK (json_valid(ours)),
    theirs TEXT NOT NULL CHECK (json_valid(theirs)),
    status TEXT NOT NULL DEFAULT 'open',
    position INTEGER NOT NULL REFERENCES events(position)
) STRICT;

CREATE INDEX conflicts_by_memory ON conflicts(memory_id, status, position);

CREATE TABLE bindings (
    binding_id TEXT PRIMARY KEY,
    memory_id TEXT NOT NULL,
    source_id TEXT UNIQUE,
    root_id TEXT,
    relative_path TEXT,
    baseline TEXT CHECK (json_valid(baseline)),
    version INTEGER NOT NULL CHECK (version > 0),
    position INTEGER NOT NULL REFERENCES events(position)
) STRICT;

-- Freeze target identity and policy at preview time. NULL baseline means absent.
CREATE TABLE plans (
    plan_id TEXT PRIMARY KEY,
    binding_id TEXT NOT NULL REFERENCES bindings(binding_id),
    memory_id TEXT NOT NULL,
    version INTEGER NOT NULL,
    scope TEXT NOT NULL,
    harness TEXT NOT NULL,
    root_id TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    parent_id TEXT NOT NULL,
    policy_version INTEGER NOT NULL,
    baseline TEXT CHECK (json_valid(baseline)),
    expected_ref TEXT NOT NULL CHECK (json_valid(expected_ref)),
    correlation_id TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'planned',
    position INTEGER NOT NULL REFERENCES events(position),
    FOREIGN KEY (memory_id, version) REFERENCES revisions(memory_id, version)
) STRICT;

CREATE TABLE operations (
    operation_id TEXT PRIMARY KEY,
    plan_id TEXT NOT NULL UNIQUE REFERENCES plans(plan_id),
    expected_ref TEXT NOT NULL CHECK (json_valid(expected_ref)),
    backup_ref TEXT CHECK (json_valid(backup_ref)),
    correlation_id TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'prepared',
    position INTEGER NOT NULL REFERENCES events(position)
) STRICT;

CREATE VIRTUAL TABLE memory_fts USING fts5(
    memory_id UNINDEXED, scope UNINDEXED, body, tokenize='unicode61'
);
