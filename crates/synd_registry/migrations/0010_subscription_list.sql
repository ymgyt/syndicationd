CREATE VIEW subscription_list AS
SELECT
    s.subscriber_id,
    s.feed_pk,
    f.url AS feed_url,
    s.labels_json AS labels,
    s.crawl_policy_json AS crawl_policy,
    s.subscribed_at
FROM feed_subscription AS s
JOIN feed AS f ON f.pk = s.feed_pk;
