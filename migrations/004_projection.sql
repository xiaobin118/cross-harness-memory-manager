-- Only explicit, manager-owned bindings receive a parent identity. The
-- identity also prevents two project aliases from sharing a physical target.
ALTER TABLE bindings ADD COLUMN parent_id TEXT;
CREATE UNIQUE INDEX managed_targets ON bindings(parent_id,relative_path)
    WHERE parent_id IS NOT NULL;
ALTER TABLE operations ADD COLUMN changed INTEGER NOT NULL DEFAULT 1 CHECK(changed IN (0,1));
CREATE INDEX pending_operations ON operations(status,plan_id);
CREATE INDEX plans_by_memory ON plans(memory_id,status);
