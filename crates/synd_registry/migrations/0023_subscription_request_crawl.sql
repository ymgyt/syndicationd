-- Crawl requests are deleted on completion. Keep their IDs in the request history.
CREATE TABLE subscription_request_crawl (
    subscription_request_id BLOB NOT NULL REFERENCES subscription_request(id),
    crawl_request_id        BLOB NOT NULL,
    PRIMARY KEY (subscription_request_id, crawl_request_id)
);

-- The NOT NULL constraint on payload_json rejects an event with no matching feed.
UPDATE event_journal AS e
SET payload_json = (
    SELECT json_set(e.payload_json, '$.feed_id', lower(hex(f.id)))
    FROM feed AS f
    WHERE f.url = json_extract(e.payload_json, '$.subscription.feed_url')
)
WHERE event_type = 'sub.feed.subscribed';
