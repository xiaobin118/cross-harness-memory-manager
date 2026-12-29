-- SQLite CLI: sqlite3 -batch -bail :memory: ".read docs/experiments/mixed-codex.sql"
-- Synthetic public raw_memories.md. This models a policy over supplied byte
-- ranges. It does not parse Markdown, validate cwd, or grant write access.
PRAGMA temp_store = MEMORY;
CREATE TEMP TABLE checks (
  scenario TEXT PRIMARY KEY, observed INTEGER NOT NULL, expected INTEGER NOT NULL,
  CHECK (observed = expected)
);
CREATE TEMP TABLE snapshots (
  id INTEGER PRIMARY KEY, registered_project TEXT NOT NULL, raw BLOB NOT NULL
);
INSERT INTO snapshots VALUES (1, 'A', CAST('# Raw Memories

## Thread `alpha`
cwd: /a
构建 cache alphaonly

## Thread `beta`
cwd: /b
cache cache cache betaonly
' AS BLOB));

-- Negative control. A project filter cannot repair a mislabeled whole file.
CREATE VIRTUAL TABLE temp.naive USING fts5(project UNINDEXED, body);
INSERT INTO naive SELECT registered_project, CAST(raw AS TEXT) FROM snapshots;
INSERT INTO checks VALUES ('control: A sees B through root label',
  (SELECT count(*) FROM naive WHERE project='A' AND naive MATCH 'betaonly'), 1);
DROP TABLE temp.naive;

-- An independent reviewer supplies the project assignments. These fixed
-- anchors locate the two known fixture ranges [start_byte, end_byte).
-- BLOB offsets count bytes even across the multibyte text in the first thread.
CREATE TEMP TABLE evidence (
  snapshot_id INTEGER NOT NULL, parser_version INTEGER NOT NULL,
  start_byte INTEGER NOT NULL, end_byte INTEGER NOT NULL, project TEXT NOT NULL,
  PRIMARY KEY (snapshot_id, parser_version, start_byte),
  CHECK (0 <= start_byte AND start_byte < end_byte)
);
WITH bounds AS (
  SELECT id, instr(raw, CAST('## Thread `alpha`' AS BLOB))-1 AS a,
         instr(raw, CAST('## Thread `beta`' AS BLOB))-1 AS b, length(raw) AS n
  FROM snapshots
)
INSERT INTO evidence
  SELECT id, 2, a, b, 'A' FROM bounds UNION ALL SELECT id, 2, b, n, 'B' FROM bounds;

CREATE TEMP TABLE approved (
  snapshot_id INTEGER NOT NULL, parser_version INTEGER NOT NULL,
  PRIMARY KEY (snapshot_id, parser_version)
);
CREATE TEMP VIEW eligible AS
  SELECT e.project, CAST(substr(s.raw, e.start_byte+1, e.end_byte-e.start_byte) AS TEXT) AS body
  FROM evidence e JOIN approved USING (snapshot_id, parser_version)
  JOIN snapshots s ON s.id=e.snapshot_id WHERE e.end_byte <= length(s.raw);
CREATE VIRTUAL TABLE temp.scoped USING fts5(project UNINDEXED, body);

-- Current whole-file rule v1 has no matching evidence. Keep the snapshot
-- available for review without admitting it to a project search or export.
INSERT INTO approved VALUES (1, 1);
INSERT INTO scoped SELECT * FROM eligible;
INSERT INTO checks VALUES
  ('v1: source retained', (SELECT count(*) FROM snapshots), 1),
  ('v1: project search rows', (SELECT count(*) FROM scoped), 0),
  ('v1: eligible ranges', (SELECT count(*) FROM eligible), 0);

-- Hypothetical v2. Rebuild from the same immutable snapshot.
INSERT INTO approved VALUES (1, 2);
DELETE FROM scoped;
INSERT INTO scoped SELECT * FROM eligible;
INSERT INTO checks VALUES
  ('v2: two ranges', (SELECT count(*) FROM scoped), 2),
  ('v2: exact thread boundaries', (SELECT count(*) FROM snapshots s, scoped a, scoped b
    WHERE a.project='A' AND b.project='B' AND instr(b.body,'## Thread `beta`')=1
      AND CAST(a.body || b.body AS BLOB)=substr(s.raw,instr(s.raw,CAST('## Thread' AS BLOB)))), 1),
  ('A: own term', (SELECT count(*) FROM scoped WHERE project='A' AND scoped MATCH 'alphaonly'), 1),
  ('A: foreign term', (SELECT count(*) FROM scoped WHERE project='A' AND scoped MATCH 'betaonly'), 0),
  ('B: own term', (SELECT count(*) FROM scoped WHERE project='B' AND scoped MATCH 'betaonly'), 1),
  ('B: foreign term', (SELECT count(*) FROM scoped WHERE project='B' AND scoped MATCH 'alphaonly'), 0),
  ('A: shared term', (SELECT count(*) FROM scoped WHERE project='A' AND scoped MATCH 'cache'), 1),
  ('B: shared term', (SELECT count(*) FROM scoped WHERE project='B' AND scoped MATCH 'cache'), 1),
  ('A: snippet excludes B', (SELECT instr(snippet(scoped,1,'[',']','...',32),'betaonly')
                            FROM scoped WHERE project='A' AND scoped MATCH 'cache'), 0),
  ('B: snippet excludes A', (SELECT instr(snippet(scoped,1,'[',']','...',32),'alphaonly')
                            FROM scoped WHERE project='B' AND scoped MATCH 'cache'), 0);

-- Withdraw v2 approval. The old evidence remains for audit, never as a
-- fallback when the active rule lacks a reliable scope.
BEGIN;
DELETE FROM approved WHERE snapshot_id=1 AND parser_version=2;
DELETE FROM scoped;
INSERT INTO scoped SELECT * FROM eligible;
INSERT INTO checks VALUES
  ('revoked: eligible ranges', (SELECT count(*) FROM eligible), 0),
  ('revoked: project search rows', (SELECT count(*) FROM scoped), 0),
  ('revoked: shared term', (SELECT count(*) FROM scoped WHERE scoped MATCH 'cache'), 0),
  ('revoked: both original threads retained', (SELECT count(*) FROM snapshots WHERE id=1
    AND instr(raw, CAST('alphaonly' AS BLOB))>0 AND instr(raw, CAST('betaonly' AS BLOB))>0), 1);
COMMIT;
SELECT sqlite_version() AS sqlite_version;
SELECT * FROM checks ORDER BY rowid;
