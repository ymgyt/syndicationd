CREATE TABLE "entry" (
    "entry_id" TEXT NOT NULL,
    "feed_id" BLOB NOT NULL,
    "entry_json" TEXT NOT NULL,
    "order_time" TEXT NOT NULL,
    PRIMARY KEY ("entry_id"),
    CHECK (json_valid(entry_json)),
    FOREIGN KEY (feed_id) REFERENCES feed(id)
);
-- #[toasty::breakpoint]
CREATE UNIQUE INDEX "index_entry_by_feed_id_and_entry_id" ON "entry" ("feed_id", "entry_id");
-- #[toasty::breakpoint]
CREATE TABLE "feed_subscription" (
    "subscription_id" BLOB NOT NULL,
    "feed_id" BLOB NOT NULL,
    "labels" TEXT NOT NULL DEFAULT '{}',
    "polling" TEXT NOT NULL,
    "polling_interval_seconds" INTEGER,
    "subscribed_at" TEXT NOT NULL,
    PRIMARY KEY ("subscription_id"),
    CHECK (typeof(subscription_id) = 'blob' AND length(subscription_id) = 16),
    CHECK (json_valid(labels) AND json_type(labels) = 'object'),
    CHECK (
        (polling = 'never' AND polling_interval_seconds IS NULL)
        OR (polling = 'every' AND typeof(polling_interval_seconds) = 'integer' AND polling_interval_seconds > 0)
    ),
    FOREIGN KEY (feed_id) REFERENCES feed(id)
);
-- #[toasty::breakpoint]
CREATE UNIQUE INDEX "index_feed_subscription_by_feed_id" ON "feed_subscription" ("feed_id");
-- #[toasty::breakpoint]
CREATE TABLE "blob" (
    "pk" INTEGER NOT NULL PRIMARY KEY,
    "digest" BLOB NOT NULL,
    "compression_algo" TEXT NOT NULL,
    "uncompressed_len" INTEGER NOT NULL,
    "bytes" BLOB NOT NULL,
    "created_at" TEXT NOT NULL
);
-- #[toasty::breakpoint]
CREATE UNIQUE INDEX "index_blob_by_digest" ON "blob" ("digest");
-- #[toasty::breakpoint]
CREATE TABLE "subscription_request" (
    "id" BLOB NOT NULL,
    "url" TEXT NOT NULL,
    "labels" TEXT NOT NULL DEFAULT '{}',
    "polling" TEXT NOT NULL,
    "polling_interval_seconds" INTEGER,
    "requested_at" TEXT NOT NULL,
    "state" TEXT NOT NULL,
    "feed_id" BLOB,
    PRIMARY KEY ("id"),
    CHECK (length(id) = 16),
    CHECK (json_valid(labels) AND json_type(labels) = 'object'),
    CHECK (
        (polling = 'never' AND polling_interval_seconds IS NULL)
        OR (polling = 'every' AND typeof(polling_interval_seconds) = 'integer' AND polling_interval_seconds > 0)
    ),
    CHECK (state IN ('pending', 'succeeded', 'cancelled')),
    CHECK ((state = 'succeeded') = (feed_id IS NOT NULL)),
    FOREIGN KEY (feed_id) REFERENCES feed(id)
);
-- #[toasty::breakpoint]
CREATE TABLE "subscription_request_crawl" (
    "subscription_request_id" BLOB NOT NULL,
    "crawl_request_id" BLOB NOT NULL,
    PRIMARY KEY ("subscription_request_id", "crawl_request_id"),
    FOREIGN KEY (subscription_request_id) REFERENCES subscription_request(id)
);
-- #[toasty::breakpoint]
CREATE TABLE "crawl_request" (
    "id" BLOB NOT NULL,
    "url" TEXT NOT NULL,
    "requested_at" TEXT NOT NULL,
    PRIMARY KEY ("id")
);
-- #[toasty::breakpoint]
CREATE TABLE "crawl_target" (
    "feed_id" BLOB NOT NULL,
    "state" TEXT NOT NULL,
    "effective_policy" TEXT,
    "effective_policy_interval_seconds" INTEGER,
    PRIMARY KEY ("feed_id"),
    CHECK (
        (state = 'inactive' AND effective_policy IS NULL AND effective_policy_interval_seconds IS NULL)
        OR (state = 'active' AND effective_policy IS 'never' AND effective_policy_interval_seconds IS NULL)
        OR (state = 'active' AND effective_policy IS 'every'
            AND typeof(effective_policy_interval_seconds) = 'integer' AND effective_policy_interval_seconds > 0)
    ),
    FOREIGN KEY (feed_id) REFERENCES feed(id)
);
-- #[toasty::breakpoint]
CREATE TABLE "crawl_state" (
    "url" TEXT NOT NULL,
    "last_started_at" TEXT NOT NULL,
    "last_finished_at" TEXT NOT NULL,
    "last_http_status" INTEGER,
    "last_error_kind" TEXT,
    "failure_streak" INTEGER NOT NULL,
    "retry_after" TEXT,
    "etag" TEXT,
    "last_modified" TEXT,
    PRIMARY KEY ("url")
);
-- #[toasty::breakpoint]
CREATE TABLE "crawl_result" (
    "job_id" TEXT NOT NULL,
    "url" TEXT NOT NULL,
    "started_at" TEXT NOT NULL,
    "finished_at" TEXT NOT NULL,
    "if_none_match" TEXT,
    "if_modified_since" TEXT,
    "response" BOOLEAN,
    "response_url" TEXT,
    "response_status" INTEGER,
    "response_fetched_at" TEXT,
    "response_etag" TEXT,
    "response_last_modified" TEXT,
    "response_retry_after" TEXT,
    "body_blob_pk" INTEGER,
    "failure" BOOLEAN,
    "failure_kind" TEXT,
    "failure_message" TEXT,
    PRIMARY KEY ("job_id"),
    CHECK (
        (response IS 1 AND response_url IS NOT NULL AND response_fetched_at IS NOT NULL
            AND typeof(response_status) = 'integer' AND response_status BETWEEN 0 AND 65535)
        OR (response IS NULL AND response_url IS NULL AND response_status IS NULL
            AND response_fetched_at IS NULL AND response_etag IS NULL
            AND response_last_modified IS NULL AND response_retry_after IS NULL)
    ),
    CHECK (
        (failure IS 1 AND failure_message IS NOT NULL AND failure_kind IS NOT NULL
            AND failure_kind IN ('connect', 'timeout', 'request', 'body', 'too_large', 'unsupported', 'other'))
        OR (failure IS NULL AND failure_kind IS NULL AND failure_message IS NULL)
    ),
    CHECK (
        (response IS NULL AND failure IS 1 AND body_blob_pk IS NULL)
        OR (response_status IS 304 AND failure IS NULL AND body_blob_pk IS NULL)
        OR (response IS 1 AND response_status <> 304
            AND (failure IS 1) <> (body_blob_pk IS NOT NULL))
    ),
    FOREIGN KEY (body_blob_pk) REFERENCES blob(pk)
);
-- #[toasty::breakpoint]
CREATE TABLE "feed_entry" (
    "feed_id" BLOB NOT NULL,
    "entry_id" TEXT NOT NULL,
    PRIMARY KEY ("feed_id", "entry_id"),
    FOREIGN KEY (feed_id, entry_id) REFERENCES entry(feed_id, entry_id)
);
-- #[toasty::breakpoint]
CREATE TABLE "timeline_entry" (
    "timeline_id" BLOB NOT NULL,
    "entry_id" TEXT NOT NULL,
    "order_time" TEXT NOT NULL,
    "seq" INTEGER NOT NULL,
    "deleted" BOOLEAN NOT NULL DEFAULT 0,
    PRIMARY KEY ("timeline_id", "entry_id"),
    FOREIGN KEY (entry_id) REFERENCES entry(entry_id),
    FOREIGN KEY (timeline_id) REFERENCES timeline(timeline_id)
);
-- #[toasty::breakpoint]
CREATE UNIQUE INDEX "index_timeline_entry_by_timeline_id_and_seq" ON "timeline_entry" ("timeline_id", "seq");
-- #[toasty::breakpoint]
CREATE TABLE "event_journal" (
    "position" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "event_type" TEXT NOT NULL,
    "occurred_at" TEXT NOT NULL,
    "payload_json" TEXT NOT NULL,
    CHECK (json_valid(payload_json))
);
-- #[toasty::breakpoint]
CREATE INDEX "index_event_journal_by_event_type_and_position" ON "event_journal" ("event_type", "position");
-- #[toasty::breakpoint]
CREATE TABLE "crawl_job_crawl_request" (
    "job_id" TEXT NOT NULL,
    "request_id" BLOB NOT NULL,
    PRIMARY KEY ("job_id", "request_id"),
    FOREIGN KEY (job_id) REFERENCES crawl_result(job_id)
);
-- #[toasty::breakpoint]
CREATE TABLE "feed" (
    "id" BLOB NOT NULL,
    "url" TEXT NOT NULL,
    "inner_json" TEXT NOT NULL,
    "body_blob_pk" INTEGER NOT NULL,
    PRIMARY KEY ("id"),
    CHECK (typeof(id) = 'blob' AND length(id) = 16),
    CHECK (json_valid(inner_json)),
    FOREIGN KEY (body_blob_pk) REFERENCES blob(pk)
);
-- #[toasty::breakpoint]
CREATE UNIQUE INDEX "index_feed_by_url" ON "feed" ("url");
-- #[toasty::breakpoint]
CREATE TABLE "event_cursor" (
    "processor" TEXT NOT NULL,
    "position" INTEGER NOT NULL,
    PRIMARY KEY ("processor")
);
-- #[toasty::breakpoint]
CREATE TABLE "timeline" (
    "timeline_id" BLOB NOT NULL,
    "name" TEXT NOT NULL,
    "last_seq" INTEGER NOT NULL DEFAULT 0,
    "filter_expression" TEXT NOT NULL DEFAULT 'true',
    "deleted_at" TEXT,
    PRIMARY KEY ("timeline_id")
);
-- #[toasty::breakpoint]
CREATE INDEX entry_feed_order_idx
    ON entry(feed_id, order_time DESC, entry_id DESC);
-- #[toasty::breakpoint]
CREATE INDEX feed_subscription_order_idx
    ON feed_subscription(subscribed_at, subscription_id);
-- #[toasty::breakpoint]
CREATE UNIQUE INDEX pending_subscription_request
    ON subscription_request(url) WHERE state = 'pending';
-- #[toasty::breakpoint]
CREATE UNIQUE INDEX timeline_active_name_idx
    ON timeline(name) WHERE deleted_at IS NULL;
-- #[toasty::breakpoint]
CREATE INDEX timeline_entry_order_idx
    ON timeline_entry(timeline_id, order_time DESC, entry_id DESC)
    WHERE deleted = 0;
-- #[toasty::breakpoint]
CREATE INDEX timeline_entry_visible_entry_idx
    ON timeline_entry(entry_id, timeline_id)
    WHERE deleted = 0;
