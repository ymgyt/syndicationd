CREATE TABLE subscription_request (
    id            BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    subscriber_id TEXT NOT NULL,
    url           TEXT NOT NULL,
    attrs_json    TEXT NOT NULL CHECK (json_valid(attrs_json)),
    requested_at  INTEGER NOT NULL, -- Unix microseconds
    state         TEXT NOT NULL CHECK (state IN ('pending', 'succeeded', 'cancelled')),
    feed_id       BLOB REFERENCES feed(id),
    CHECK ((state = 'succeeded') = (feed_id IS NOT NULL))
);

CREATE UNIQUE INDEX pending_subscription_request
    ON subscription_request(url, subscriber_id) WHERE state = 'pending';
