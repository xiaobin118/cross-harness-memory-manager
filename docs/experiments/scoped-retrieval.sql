-- SQLite CLI: sqlite3 -batch -bail :memory: ".read docs/experiments/scoped-retrieval.sql"
-- Synthetic public text only. No files, persistent tables or production migrations.
PRAGMA temp_store = MEMORY;
CREATE VIRTUAL TABLE temp.words USING fts5(project UNINDEXED, body, tokenize='unicode61');
CREATE VIRTUAL TABLE temp.grams USING fts5(body, tokenize='trigram');
INSERT INTO words(rowid, project, body) VALUES
  (1, 'demo', '在发布前检查构建缓存是否过期'),
  (2, 'demo', 'check the cache before publishing a release'),
  (3, 'other', 'cache cache cache');
INSERT INTO grams(rowid, body) SELECT rowid, body FROM words;

-- Fail the CLI command if any expected outcome changes.
CREATE TEMP TABLE checks (
  scenario TEXT PRIMARY KEY,
  observed INTEGER NOT NULL,
  expected INTEGER NOT NULL,
  CHECK (observed = expected)
);

INSERT INTO checks VALUES
  ('unicode61: cache', (SELECT count(*) FROM words WHERE words MATCH 'cache' AND project='demo'), 1),
  ('unicode61: 构建缓存', (SELECT count(*) FROM words WHERE words MATCH '构建缓存' AND project='demo'), 0),
  ('unicode61: 缓存', (SELECT count(*) FROM words WHERE words MATCH '缓存' AND project='demo'), 0),
  ('trigram: 构建缓存', (SELECT count(*) FROM grams JOIN words ON words.rowid=grams.rowid
                     WHERE grams MATCH '构建缓存' AND project='demo'), 1),
  ('trigram: 缓存', (SELECT count(*) FROM grams JOIN words ON words.rowid=grams.rowid
                   WHERE grams MATCH '缓存' AND project='demo'), 0),
  ('literal: 缓存', (SELECT count(*) FROM words WHERE project='demo' AND instr(body, '缓存')>0), 1);

-- Both queries suppress other projects in the final result. Only the second
-- can recover the best authorized match when the global winner is ineligible.
WITH global_first AS MATERIALIZED (
  SELECT project FROM words WHERE words MATCH 'cache' ORDER BY rank, rowid LIMIT 1
)
INSERT INTO checks SELECT 'filter after top 1', count(*), 0 FROM global_first WHERE project='demo';

WITH scoped_first AS (
  SELECT rowid FROM words WHERE words MATCH 'cache' AND project='demo' ORDER BY rank, rowid LIMIT 1
)
INSERT INTO checks SELECT 'filter before top 1', count(*), 1 FROM scoped_first WHERE rowid=2;

SELECT sqlite_version() AS sqlite_version;
SELECT * FROM checks ORDER BY rowid;
