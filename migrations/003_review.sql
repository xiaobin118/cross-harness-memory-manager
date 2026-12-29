-- last_body retains the last readable bytes through a gap. Keep the decision
-- on those bytes independently of the most recent availability notification.
ALTER TABLE bindings ADD COLUMN last_rejected INTEGER NOT NULL DEFAULT 0
    CHECK (last_rejected IN (0,1));

CREATE TABLE merge_plans (
    plan_id TEXT PRIMARY KEY,
    payload TEXT NOT NULL CHECK (json_valid(payload)),
    position INTEGER NOT NULL UNIQUE REFERENCES events(position),
    applied_position INTEGER UNIQUE REFERENCES events(position)
) STRICT;

-- A resolution can request a new preview. This never grants permission to
-- write, even if the endpoint supported projections at the time of review.
CREATE TABLE projection_intents (
    binding_id TEXT NOT NULL REFERENCES bindings(binding_id),
    memory_id TEXT NOT NULL,
    version INTEGER NOT NULL,
    position INTEGER NOT NULL REFERENCES events(position),
    PRIMARY KEY (position, binding_id),
    FOREIGN KEY (memory_id,version) REFERENCES revisions(memory_id,version)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX conflicts_by_status ON conflicts(status,position);
