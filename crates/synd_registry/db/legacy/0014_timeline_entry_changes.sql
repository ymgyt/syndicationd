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
JOIN timeline AS t ON t.timeline_id = te.timeline_id
JOIN entry AS e ON e.entry_id = te.entry_id
JOIN feed AS f ON f.pk = e.feed_pk
LEFT JOIN feed_snapshot AS fs ON fs.feed_pk = f.pk
LEFT JOIN feed_subscription AS s ON s.feed_pk = f.pk AND s.subscriber_id = t.subscriber_id;
