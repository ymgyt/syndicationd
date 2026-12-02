-- Rebuild both sides of the foreign key to replace the original UNIQUE constraint.
DROP VIEW timeline_entry_list;
DROP VIEW timeline_entry_changes;
ALTER TABLE timeline RENAME TO old_timeline;
ALTER TABLE timeline_entry RENAME TO old_timeline_entry;

CREATE TABLE timeline (
    timeline_id       BLOB NOT NULL PRIMARY KEY,
    subscriber_id     TEXT NOT NULL,
    name              TEXT NOT NULL,
    last_seq          INTEGER NOT NULL DEFAULT 0,
    filter_expression TEXT NOT NULL DEFAULT 'true',
    deleted_at        DATETIME
);
CREATE UNIQUE INDEX timeline_active_name_idx
    ON timeline(subscriber_id, name) WHERE deleted_at IS NULL;

INSERT INTO timeline (timeline_id, subscriber_id, name, last_seq, filter_expression)
SELECT timeline_id, subscriber_id, name, last_seq, filter_expression FROM old_timeline;

CREATE TABLE timeline_entry (
    timeline_id BLOB NOT NULL REFERENCES timeline(timeline_id),
    entry_id    TEXT NOT NULL REFERENCES entry(entry_id),
    order_time  DATETIME NOT NULL,
    seq         INTEGER NOT NULL,
    deleted     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (timeline_id, entry_id)
);

INSERT INTO timeline_entry (timeline_id, entry_id, order_time, seq, deleted)
SELECT timeline_id, entry_id, order_time, seq, deleted FROM old_timeline_entry;

DROP TABLE old_timeline_entry;
DROP TABLE old_timeline;

CREATE INDEX timeline_entry_order_idx
    ON timeline_entry(timeline_id, order_time DESC, entry_id DESC)
    WHERE deleted = 0;
CREATE INDEX timeline_entry_seq_idx ON timeline_entry(timeline_id, seq);
CREATE INDEX timeline_entry_visible_entry_idx
    ON timeline_entry(entry_id, timeline_id)
    WHERE deleted = 0;

CREATE VIEW timeline_entry_list AS
SELECT
    te.timeline_id,
    te.entry_id,
    te.order_time,
    e.entry_json AS entry,
    f.url AS feed_url,
    fs.meta_json AS feed_meta,
    s.labels_json AS subscription_labels
FROM timeline_entry AS te
JOIN timeline AS t ON t.timeline_id = te.timeline_id AND t.deleted_at IS NULL
JOIN entry AS e ON e.entry_id = te.entry_id
JOIN feed AS f ON f.pk = e.feed_pk
JOIN feed_snapshot AS fs ON fs.feed_pk = f.pk
JOIN feed_subscription AS s ON s.feed_pk = f.pk AND s.subscriber_id = t.subscriber_id
WHERE te.deleted = 0;

CREATE VIEW timeline_entry_changes AS
SELECT
    te.timeline_id,
    te.entry_id,
    te.seq,
    te.order_time,
    (te.deleted != 0 OR s.subscriber_id IS NULL) AS removed,
    e.entry_json,
    f.url AS feed_url,
    fs.meta_json,
    COALESCE(s.labels_json, '{}') AS labels_json
FROM timeline_entry AS te
JOIN timeline AS t ON t.timeline_id = te.timeline_id AND t.deleted_at IS NULL
JOIN entry AS e ON e.entry_id = te.entry_id
JOIN feed AS f ON f.pk = e.feed_pk
LEFT JOIN feed_snapshot AS fs ON fs.feed_pk = f.pk
LEFT JOIN feed_subscription AS s ON s.feed_pk = f.pk AND s.subscriber_id = t.subscriber_id;
