-- v6 only acknowledged accepted submissions. A NULL reason preserves every
-- such cursor. The sequence, payload digest and reason move as a unit.
ALTER TABLE evidence_agents ADD COLUMN last_termination TEXT CHECK (
    last_termination IS NULL OR
    (last_seq > 0 AND last_termination IN ('stale-version', 'stale-binding'))
);
