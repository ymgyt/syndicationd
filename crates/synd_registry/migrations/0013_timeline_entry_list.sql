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
JOIN timeline AS t ON t.timeline_id = te.timeline_id
JOIN entry AS e ON e.entry_id = te.entry_id
JOIN feed AS f ON f.pk = e.feed_pk
JOIN feed_snapshot AS fs ON fs.feed_pk = f.pk
JOIN feed_subscription AS s ON s.feed_pk = f.pk AND s.subscriber_id = t.subscriber_id
WHERE te.deleted = 0;
