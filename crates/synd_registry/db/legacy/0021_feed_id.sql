-- The registry prepares temp.feed_ids (pk, id) in the migration transaction.
DROP VIEW subscription_list;
DROP VIEW timeline_entry_list;
DROP VIEW timeline_entry_changes;

ALTER TABLE feed RENAME TO old_feed;
ALTER TABLE feed_subscription RENAME TO old_feed_subscription;
ALTER TABLE crawl_target RENAME TO old_crawl_target;
ALTER TABLE feed_snapshot RENAME TO old_feed_snapshot;
ALTER TABLE entry RENAME TO old_entry;
ALTER TABLE feed_entry RENAME TO old_feed_entry;
ALTER TABLE timeline_entry RENAME TO old_timeline_entry;

CREATE TABLE feed (
    id  BLOB NOT NULL PRIMARY KEY CHECK (typeof(id) = 'blob' AND length(id) = 16),
    url TEXT NOT NULL UNIQUE
);

INSERT INTO feed (id, url)
SELECT m.id, f.url FROM old_feed AS f LEFT JOIN temp.feed_ids AS m ON m.pk = f.pk;

CREATE TABLE feed_subscription (
    subscriber_id     TEXT NOT NULL,
    feed_id           BLOB NOT NULL,
    crawl_policy_json TEXT NOT NULL CHECK (json_valid(crawl_policy_json)),
    subscribed_at     DATETIME NOT NULL,
    labels_json       TEXT NOT NULL DEFAULT '{}'
    CHECK (json_valid(labels_json) AND json_type(labels_json) = 'object'),

    PRIMARY KEY (subscriber_id, feed_id),
    FOREIGN KEY (feed_id) REFERENCES feed(id)
);

INSERT INTO feed_subscription (subscriber_id, feed_id, crawl_policy_json, subscribed_at, labels_json)
SELECT s.subscriber_id, m.id, s.crawl_policy_json, s.subscribed_at, s.labels_json
FROM old_feed_subscription AS s LEFT JOIN temp.feed_ids AS m ON m.pk = s.feed_pk;

CREATE TABLE crawl_target (
    feed_id               BLOB NOT NULL PRIMARY KEY,
    state                 TEXT NOT NULL, -- 'active' | 'inactive'
    effective_policy_json TEXT CHECK (effective_policy_json IS NULL OR json_valid(effective_policy_json)),

    FOREIGN KEY (feed_id) REFERENCES feed(id)
);

INSERT INTO crawl_target (feed_id, state, effective_policy_json)
SELECT m.id, s.state, s.effective_policy_json
FROM old_crawl_target AS s LEFT JOIN temp.feed_ids AS m ON m.pk = s.feed_pk;

CREATE TABLE feed_snapshot (
    feed_id      BLOB NOT NULL PRIMARY KEY,
    meta_json    TEXT NOT NULL CHECK (json_valid(meta_json)),
    body_blob_pk INTEGER NOT NULL,

    FOREIGN KEY (feed_id)      REFERENCES feed(id),
    FOREIGN KEY (body_blob_pk) REFERENCES blob(pk)
);

INSERT INTO feed_snapshot (feed_id, meta_json, body_blob_pk)
SELECT m.id, s.meta_json, s.body_blob_pk
FROM old_feed_snapshot AS s LEFT JOIN temp.feed_ids AS m ON m.pk = s.feed_pk;

CREATE TABLE entry (
    entry_id   TEXT PRIMARY KEY,
    feed_id    BLOB NOT NULL,
    entry_json TEXT NOT NULL CHECK (json_valid(entry_json)),
    order_time DATETIME NOT NULL,

    UNIQUE (feed_id, entry_id),
    FOREIGN KEY (feed_id) REFERENCES feed(id)
);

INSERT INTO entry (entry_id, feed_id, entry_json, order_time)
SELECT s.entry_id, m.id, s.entry_json, s.order_time
FROM old_entry AS s LEFT JOIN temp.feed_ids AS m ON m.pk = s.feed_pk;

CREATE TABLE feed_entry (
    feed_id  BLOB NOT NULL,
    entry_id TEXT NOT NULL,

    PRIMARY KEY (feed_id, entry_id),
    FOREIGN KEY (feed_id, entry_id)
        REFERENCES entry(feed_id, entry_id)
);

INSERT INTO feed_entry (feed_id, entry_id)
SELECT m.id, s.entry_id
FROM old_feed_entry AS s LEFT JOIN temp.feed_ids AS m ON m.pk = s.feed_pk;

CREATE TABLE timeline_entry (
    timeline_id BLOB NOT NULL REFERENCES timeline(timeline_id),
    entry_id    TEXT NOT NULL REFERENCES entry(entry_id),
    order_time  DATETIME NOT NULL,
    seq         INTEGER NOT NULL,
    deleted     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (timeline_id, entry_id)
);

INSERT INTO timeline_entry (timeline_id, entry_id, order_time, seq, deleted)
SELECT s.timeline_id, s.entry_id, s.order_time, s.seq, s.deleted
FROM old_timeline_entry AS s;

DROP TABLE old_timeline_entry;
DROP TABLE old_feed_entry;
DROP TABLE old_entry;
DROP TABLE old_feed_snapshot;
DROP TABLE old_crawl_target;
DROP TABLE old_feed_subscription;
DROP TABLE old_feed;
DROP TABLE temp.feed_ids;

CREATE INDEX entry_feed_order_idx
    ON entry(feed_id, order_time DESC, entry_id DESC);
CREATE INDEX feed_subscription_feed_idx ON feed_subscription(feed_id);
CREATE INDEX timeline_entry_order_idx
    ON timeline_entry(timeline_id, order_time DESC, entry_id DESC)
    WHERE deleted = 0;
CREATE INDEX timeline_entry_seq_idx ON timeline_entry(timeline_id, seq);
CREATE INDEX timeline_entry_visible_entry_idx
    ON timeline_entry(entry_id, timeline_id)
    WHERE deleted = 0;

CREATE VIEW subscription_list AS
SELECT
    s.subscriber_id,
    s.feed_id,
    f.url AS feed_url,
    s.labels_json AS labels,
    s.crawl_policy_json AS crawl_policy,
    s.subscribed_at
FROM feed_subscription AS s
JOIN feed AS f ON f.id = s.feed_id;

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
JOIN feed AS f ON f.id = e.feed_id
JOIN feed_snapshot AS fs ON fs.feed_id = f.id
JOIN feed_subscription AS s ON s.feed_id = f.id AND s.subscriber_id = t.subscriber_id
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
JOIN feed AS f ON f.id = e.feed_id
LEFT JOIN feed_snapshot AS fs ON fs.feed_id = f.id
LEFT JOIN feed_subscription AS s ON s.feed_id = f.id AND s.subscriber_id = t.subscriber_id;
