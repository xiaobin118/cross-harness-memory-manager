-- SQLite CLI: sqlite3 -batch -bail :memory: ".read docs/experiments/observation-order.sql"
-- A single source, one serialized collector, no conflicts. Model only, not a reducer.
-- A and B are synthetic public labels for normalized contents, not event payloads.
PRAGMA temp_store = MEMORY;
CREATE TEMP TABLE delivery (
  arrival INTEGER PRIMARY KEY, event_id TEXT, seq INTEGER, kind TEXT, value TEXT
);
INSERT INTO delivery VALUES
  (1, 'e1', 1, 'capture', 'A'),
  (2, 'e1', 1, 'capture', 'A'), -- lost acknowledgement
  (3, 'e2', 2, 'capture', 'A'), -- fresh observation, unchanged bytes
  (4, 'e4', 4, 'capture', 'A'), -- arrives before e3
  (5, 'e3', 3, 'capture', 'B'),
  (6, 'e4', 4, 'capture', 'A'),
  (7, 'e5', 5, 'ack',     'A'); -- confirmed projection, no edit

CREATE TEMP TABLE checks (
  scenario TEXT PRIMARY KEY, observed TEXT NOT NULL, expected TEXT NOT NULL,
  CHECK (observed = expected)
);
-- Never silently collapse two different payloads for one event ID.
CREATE TEMP VIEW variants AS SELECT DISTINCT event_id, seq, kind, value FROM delivery;
CREATE TEMP VIEW collisions AS
  SELECT event_id FROM variants GROUP BY event_id HAVING count(*) > 1;
INSERT INTO checks VALUES
  ('deliveries', (SELECT count(*) FROM delivery), '7'),
  ('conflicting event IDs', (SELECT count(*) FROM collisions), '0'),
  ('unique events', (SELECT count(*) FROM variants), '5'),
  ('distinct bodies', (SELECT count(DISTINCT value) FROM variants), '2');

-- The first four arrivals leave a gap at seq=3. max(seq)=4 is not a safe cursor.
WITH prefix AS (SELECT DISTINCT seq FROM delivery WHERE arrival<=4)
INSERT INTO checks
SELECT 'first missing seq', min(seq+1), '3' FROM prefix p
WHERE NOT EXISTS (SELECT 1 FROM prefix n WHERE n.seq=p.seq+1);

-- Only after closing the gap can the two histories be compared.
WITH edits AS (
  SELECT value, min(arrival) AS seen, seq FROM delivery
  WHERE kind='capture' GROUP BY event_id, seq, value
), ordering AS (
  SELECT *, lag(value) OVER (ORDER BY seq) AS by_seq,
            lag(value) OVER (ORDER BY seen) AS by_arrival FROM edits
)
INSERT INTO checks
SELECT 'arrival order', group_concat(value, '>'), 'A>B' FROM
  (SELECT value FROM ordering WHERE value IS NOT by_arrival ORDER BY seen)
UNION ALL
SELECT 'source order', group_concat(value, '>'), 'A>B>A' FROM
  (SELECT value FROM ordering WHERE value IS NOT by_seq ORDER BY seq);

INSERT INTO delivery VALUES (8, 'e4', 4, 'capture', 'wrong');
INSERT INTO checks SELECT 'bad retry detected', count(*), '1' FROM collisions;
SELECT sqlite_version() AS sqlite_version;
SELECT * FROM checks ORDER BY rowid;
