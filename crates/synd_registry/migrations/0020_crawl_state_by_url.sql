-- An HTTP endpoint can have crawl history before a feed is registered.
ALTER TABLE crawl_state RENAME TO crawl_state_by_feed;

CREATE TABLE crawl_state (
    url              TEXT PRIMARY KEY NOT NULL,
    last_started_at  DATETIME NOT NULL,
    last_finished_at DATETIME NOT NULL,
    last_http_status INTEGER,
    last_error_kind  TEXT,
    failure_streak   INTEGER NOT NULL,
    retry_after      DATETIME,
    etag             TEXT,
    last_modified    TEXT
);

INSERT INTO crawl_state (
    url, last_started_at, last_finished_at, last_http_status, last_error_kind,
    failure_streak, retry_after, etag, last_modified
)
SELECT f.url, s.last_started_at, s.last_finished_at, s.last_http_status, s.last_error_kind,
       s.failure_streak, s.retry_after, s.etag, s.last_modified
FROM crawl_state_by_feed s
LEFT JOIN feed f ON f.pk = s.feed_pk;

DROP TABLE crawl_state_by_feed;
