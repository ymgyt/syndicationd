-- Pending one-off fetches. Each request survives independently until served.
CREATE TABLE crawl_request (
    id           BLOB PRIMARY KEY NOT NULL,
    url          TEXT NOT NULL,
    requested_at INTEGER NOT NULL -- Unix microseconds
);

INSERT INTO crawl_request (id, url, requested_at)
SELECT r.id, f.url, r.requested_at
FROM temp.pending_crawls r
JOIN feed f ON f.pk = r.feed_pk;

DROP TABLE temp.pending_crawls;
ALTER TABLE crawl_target DROP COLUMN manual_requested_at;
