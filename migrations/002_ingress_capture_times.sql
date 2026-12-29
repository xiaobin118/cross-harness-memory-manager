-- Additive metadata, compatible with existing v1 collectors. Their successful
-- capture transaction also sets scanned=1, even when no samples changed.
CREATE TABLE IF NOT EXISTS capture_times (
    root_id TEXT PRIMARY KEY REFERENCES streams(root_id),
    last_success_at INTEGER NOT NULL
) STRICT;
CREATE TRIGGER IF NOT EXISTS capture_completed
AFTER UPDATE OF scanned ON streams WHEN NEW.scanned=1
BEGIN
    INSERT INTO capture_times(root_id,last_success_at) VALUES (NEW.root_id,unixepoch())
    ON CONFLICT(root_id) DO UPDATE SET last_success_at=excluded.last_success_at;
END;
