-- Grants and their replay cursors survive a rebuild of memory event views.
-- Revocation retires the grant ID. Re-enrollment receives a different ID.
CREATE TABLE evidence_agents (
    scope TEXT NOT NULL,
    agent_id TEXT NOT NULL CHECK (
        length(agent_id) = 32 AND instr(agent_id, char(0)) = 0
        AND agent_id NOT GLOB '*[^0-9a-f]*'
    ),
    root_id TEXT NOT NULL CHECK (
        length(root_id) = 64 AND instr(root_id, char(0)) = 0
        AND root_id NOT GLOB '*[^0-9a-f]*'
    ),
    public_key BLOB NOT NULL CHECK (length(public_key) = 32),
    last_seq INTEGER NOT NULL DEFAULT 0 CHECK (last_seq >= 0),
    last_digest BLOB CHECK (length(last_digest) = 32),
    revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1)),
    PRIMARY KEY (scope, agent_id),
    CHECK ((last_seq = 0) = (last_digest IS NULL))
) STRICT;

CREATE UNIQUE INDEX active_evidence_grant ON evidence_agents(scope, root_id, public_key)
    WHERE revoked = 0;

-- v5 observations keep NULL attribution, regardless of the producer label.
ALTER TABLE load_evidence ADD COLUMN agent_id TEXT;

-- ADD COLUMN cannot attach a composite foreign key. Validate the pair for
-- new observations, retaining old attribution when a grant is revoked.
CREATE TRIGGER evidence_requires_active_grant BEFORE INSERT ON load_evidence
WHEN NEW.agent_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM evidence_agents
    WHERE scope = NEW.scope AND agent_id = NEW.agent_id AND revoked = 0
)
BEGIN
    SELECT RAISE(ABORT, 'inactive evidence grant');
END;

CREATE INDEX evidence_by_grant ON load_evidence(scope, agent_id) WHERE agent_id IS NOT NULL;
