-- The baseline lives in bindings. A projection candidate, a rejected edit
-- or a disappearance can advance this watermark without moving that baseline.
ALTER TABLE bindings ADD COLUMN last_body TEXT CHECK (json_valid(last_body));
ALTER TABLE bindings ADD COLUMN last_action TEXT;
ALTER TABLE bindings ADD COLUMN last_head INTEGER;
ALTER TABLE bindings ADD COLUMN conflict_id TEXT REFERENCES conflicts(conflict_id);
CREATE INDEX bindings_by_root ON bindings(root_id,source_id);
