DROP VIEW event_journal_read;

CREATE TABLE event_journal_new (
    position     INTEGER PRIMARY KEY AUTOINCREMENT,
    occurred_at  DATETIME NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    event_type   TEXT NOT NULL
);

-- Compaction may have removed even the last allocated position.
INSERT INTO sqlite_sequence (name, seq)
SELECT 'event_journal_new', seq FROM sqlite_sequence WHERE name = 'event_journal';

INSERT INTO event_journal_new (position, occurred_at, payload_json, event_type)
SELECT position, occurred_at, payload_json, event_type FROM event_journal;

DROP TABLE event_journal;
ALTER TABLE event_journal_new RENAME TO event_journal;

CREATE INDEX event_journal_event_type_position_idx
    ON event_journal (event_type, position);
