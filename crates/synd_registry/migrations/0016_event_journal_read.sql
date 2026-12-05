-- Expose the generated event_type to readers without adding it to journal inserts.
CREATE VIEW event_journal_read AS
SELECT position, event_type, occurred_at, payload_json
FROM event_journal;
