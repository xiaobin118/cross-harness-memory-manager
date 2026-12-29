-- Local, removable observations live outside the immutable event log.
-- Replaying an event must neither delete evidence nor recreate forgotten rows.
CREATE TABLE load_evidence (
    scope TEXT NOT NULL,
    session_ref TEXT NOT NULL CHECK (
        length(session_ref) = 64 AND instr(session_ref, char(0)) = 0
        AND session_ref NOT GLOB '*[^0-9a-f]*'
    ),
    producer TEXT NOT NULL CHECK (producer IN ('external', 'dsh-headless')),
    memory_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    binding_position INTEGER NOT NULL CHECK (binding_position > 0),
    kind TEXT NOT NULL CHECK (kind IN ('session-loaded', 'tool-read')),
    recorded_at INTEGER NOT NULL DEFAULT (unixepoch()) CHECK (recorded_at >= 0),
    UNIQUE (scope, session_ref, producer, memory_id, source_id, version, binding_position, kind)
) STRICT;

CREATE INDEX evidence_by_time ON load_evidence(scope, recorded_at);
