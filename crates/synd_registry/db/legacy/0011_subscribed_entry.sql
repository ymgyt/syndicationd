CREATE VIEW subscribed_entry AS
SELECT
    s.subscriber_id,
    e.entry_id,
    e.entry_json AS entry,
    f.url AS feed_url,
    fs.meta_json AS feed_meta,
    s.labels_json AS subscription_labels
FROM entry AS e
JOIN feed AS f ON f.pk = e.feed_pk
JOIN feed_snapshot AS fs ON fs.feed_pk = e.feed_pk
JOIN feed_subscription AS s ON s.feed_pk = e.feed_pk;
